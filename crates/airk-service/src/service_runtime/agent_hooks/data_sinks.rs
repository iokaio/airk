// SPDX-License-Identifier: Apache-2.0
//! Bearing N5 (decision A37). After an explicit data-handling review that names one Rust struct
//! field, and a completed read of the file that declares it, follow the index's uses of the field
//! into at most six reading functions. A reader counts only with typed evidence whose full type path
//! resolves to the declaring struct: a parameter, `self` inside `impl` of that struct, or a
//! `Type { field }` pattern. A type that ends in the struct's name but does not resolve to it, or a
//! receiver the body rebinds, refuses the whole fact. In each reader, a sink from a closed set (an
//! executed `query(...)` whose SQL statement starts with `INSERT INTO` or `UPDATE .. SET` with the
//! value in a `.bind(...)`, `serde_json::to_*`, a log macro, `fs::write` or `.write_all`) is reached
//! when one of its arguments carries the field, either directly or through the single write of a
//! local. More than one reaching write, a whole-struct value in a local or an unlisted method on a
//! carried local refuses the fact. A redaction is established only for a known digest call directly
//! in the sink argument; any other call named like a redaction is reported as a candidate whose
//! effect is not established. A serde skip on the field applies only to `serde_json` serializing the
//! whole typed parameter. Output is built only from guarded tokens and verified citations.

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
    cell::RefCell,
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
/// Bytes read across the whole resolution, both stages together.
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// Local writes followed back from one sink argument; deeper provenance is unknown.
const MAX_DEPTH: usize = 4;
/// Sinks rendered; the rest are counted.
const MAX_SINKS: usize = 8;
/// Other redaction-named calls rendered for each sink; the rest are counted.
const MAX_OTHER: usize = 3;
/// Token visits, occurrence evaluations and candidate sinks charged to one resolution.
const MAX_WORK: usize = 400_000;
/// Calls named like these are candidate transforms only; their effect is not established.
const REDACTION_CUES: [&str; 4] = ["redact", "mask", "hash", "digest"];
/// Closed digest forms that establish a redaction when they wrap the field in the sink argument.
const KNOWN_DIGESTS: [(&str, &str); 3] = [
    ("Sha256", "digest"),
    ("Sha512", "digest"),
    ("blake3", "hash"),
];
/// Methods on a carried local that neither change it nor move it elsewhere.
const READ_ONLY_METHODS: [&str; 12] = [
    "len", "is_empty", "as_str", "as_bytes", "as_ref", "clone", "to_string", "to_owned", "trim",
    "chars", "bytes", "iter",
];
/// SQL builder methods that execute the statement when awaited.
const EXECUTES: [&str; 5] = ["execute", "fetch_one", "fetch_optional", "fetch_all", "fetch"];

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

/// The crate and module path of a Rust file: the directory before its last `src` names the crate
/// (with `-` as `_`), then each directory and the file stem; `lib.rs`, `main.rs` and `mod.rs` add
/// nothing.
fn module_path(path: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = path.split('/').collect();
    let src = parts.iter().rposition(|part| *part == "src")?;
    let mut out = vec![parts.get(src.checked_sub(1)?)?.replace('-', "_")];
    let (file, dirs) = parts[src + 1..].split_last()?;
    out.extend(dirs.iter().map(|dir| (*dir).to_owned()));
    let stem = file.strip_suffix(".rs")?;
    if !matches!(stem, "lib" | "main" | "mod") {
        out.push(stem.to_owned());
    }
    out.iter().all(|part| name_ok(part)).then_some(out)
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
    /// The struct's full path: crate, modules and the type name.
    full: Vec<String>,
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

/// Struct fields named like `field` (in its type when named): the type, the line, any skip and
/// whether the struct sits at the file's top level.
fn declarations(tokens: &[Token<'_>], field: &Field) -> Vec<(String, u32, Option<u32>, bool)> {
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
                found.push((name.text.to_owned(), t.line, skip, token.parent.is_none()));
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
        budget.charge_matches(tokens.len()).ok()?;
        for (ty, line, serde_skip, top) in declarations(&tokens, field) {
            if lines.contains(&line) {
                found.push((
                    Declaration {
                        path: path.to_owned(),
                        content: Sha256::digest(content.as_bytes()).into(),
                        full: Vec::new(),
                        ty,
                        line,
                        serde_skip,
                    },
                    top,
                ));
            }
        }
    }
    let [(declaration, top)] = <[_; 1]>::try_from(found).ok()?;
    // A struct inside a function or an inline module has no path this reader can name.
    if !top || !name_ok(&declaration.ty) {
        return None;
    }
    let mut full = module_path(&declaration.path)?;
    full.push(declaration.ty.clone());
    Some(Declaration {
        full,
        ..declaration
    })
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

/// The complete, current list of indexed uses, or `None` when it is cut, stale, changed or too
/// wide.
fn uses_of(reply: FindReply, field: &str) -> Option<Uses> {
    if reply.revision.parse::<RevisionToken>().is_err()
        || reply.query != field
        || reply.limit_reached.is_some()
        || reply.dropped != 0
        || !reply.changed.is_empty()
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
        if found.live != Live::Current {
            return None;
        }
        let (Some(name), Some(range)) = (found.name, found.range) else {
            untraced += 1;
            continue;
        };
        if !rust_path(&found.path) {
            untraced += 1;
            continue;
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
    /// The field, after calls named like a redaction: (call token, established digest).
    Redacted(BTreeSet<(usize, bool)>),
    Raw,
    /// Provenance the tracer cannot settle; the whole fact is refused.
    Unknown,
}

impl Carry {
    fn combine(self, other: Carry) -> Carry {
        match (self, other) {
            (Carry::Unknown, _) | (_, Carry::Unknown) => Carry::Unknown,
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
    Log(&'static str),
    FsWrite(&'static str),
    WriteAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Sink {
    at: Site,
    /// The sink's call token, so two calls on one line stay distinct.
    token: usize,
    kind: SinkKind,
    /// `serde_json` serialized the whole struct; with a serde skip it does not carry the field.
    whole: bool,
    reader: String,
    reader_at: Site,
    /// Calls named like a redaction on every reaching path, with whether each is an established
    /// digest directly in the sink argument; empty for a raw sink.
    on_path: Vec<(Site, bool)>,
    /// Calls named like a redaction in a value that reaches the sink raw by another branch.
    branch: Vec<Site>,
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

/// Whether a type occurrence is the declaring struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bind {
    Yes,
    No,
    /// It ends in the struct's name but does not resolve to it: refuse.
    Refuse,
}

/// The `use` imports of one file and whether a glob import makes bare names unresolvable.
#[derive(Default)]
struct Imports {
    names: BTreeMap<String, Vec<Vec<String>>>,
    glob: bool,
}

/// What one reader file knows about names: its module path, imports and top-level structs.
struct Scope {
    module: Vec<String>,
    imports: Imports,
    declared: BTreeSet<String>,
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

    /// One use tree from `at` to `end` under `prefix`.
    fn use_tree(&self, mut at: usize, end: usize, mut prefix: Vec<String>, out: &mut Imports) {
        if self.punct(at, "::") {
            at += 1;
        }
        loop {
            if at >= end {
                return;
            }
            if self.punct(at, "{") {
                let close = self.close(at);
                let mut item = at + 1;
                while item < close {
                    let next = (item..close)
                        .find(|&k| self.punct(k, ",") && self.tokens[k].parent == Some(at))
                        .unwrap_or(close);
                    self.use_tree(item, next, prefix.clone(), out);
                    item = next + 1;
                }
                return;
            }
            let Some(word) = self.word(at) else {
                // A glob or a shape this reader does not follow.
                out.glob = true;
                return;
            };
            if self.punct(at + 1, "::") {
                prefix.push(word.to_owned());
                at += 2;
                continue;
            }
            let mut full = prefix.clone();
            let local = if word == "self" {
                prefix.last().cloned()
            } else {
                full.push(word.to_owned());
                Some(word.to_owned())
            };
            let local = if self.word(at + 1) == Some("as") {
                self.word(at + 2).map(str::to_owned)
            } else {
                local
            };
            if let Some(local) = local {
                out.names.entry(local).or_default().push(full);
            }
            return;
        }
    }

    fn scope(&self, path: &str) -> Option<Scope> {
        let mut imports = Imports::default();
        let mut declared = BTreeSet::new();
        for (i, token) in self.tokens.iter().enumerate() {
            if token.parent.is_some() || token.opaque || token.kind != Kind::Word {
                continue;
            }
            if token.text == "use" {
                let end = (i + 1..self.tokens.len())
                    .find(|&k| self.punct(k, ";") && self.tokens[k].parent.is_none())
                    .unwrap_or(self.tokens.len());
                self.use_tree(i + 1, end, Vec::new(), &mut imports);
            } else if matches!(token.text, "struct" | "enum" | "type")
                && let Some(name) = self.word(i + 1)
            {
                declared.insert(name.to_owned());
            }
        }
        Some(Scope {
            module: module_path(path)?,
            imports,
            declared,
        })
    }

    /// The path segments of a type written ending at `last`, read backwards over `a::b::`.
    fn path_ending(&self, last: usize) -> Vec<&'a str> {
        let mut segments = vec![self.text(last)];
        let mut at = last;
        while at >= 2 && self.punct(at - 1, "::") && self.word(at - 2).is_some() {
            segments.push(self.text(at - 2));
            at -= 2;
        }
        segments.reverse();
        segments
    }

    /// Whether the written path `segments` names the declaring struct in this file's scope.
    fn bind(&self, segments: &[&str], scope: &Scope, declaration: &Declaration) -> Bind {
        if segments.last() != Some(&declaration.ty.as_str()) {
            return Bind::No;
        }
        let Some((first, rest)) = segments.split_first() else {
            return Bind::No;
        };
        let mut full: Vec<String> = match *first {
            "crate" => vec![scope.module[0].clone()],
            "self" | "super" | "Self" => return Bind::Refuse,
            name => match scope.imports.names.get(name).map(Vec::as_slice) {
                Some([one]) => one.clone(),
                Some(_) => return Bind::Refuse,
                None if rest.is_empty() => {
                    if scope.declared.contains(name) && !scope.imports.glob {
                        let mut here = scope.module.clone();
                        here.push(name.to_owned());
                        here
                    } else {
                        return Bind::Refuse;
                    }
                }
                None => vec![name.to_owned()],
            },
        };
        match full.first().map(String::as_str) {
            Some("crate") => full[0] = scope.module[0].clone(),
            Some("self" | "super") => return Bind::Refuse,
            _ => {}
        }
        full.extend(rest.iter().map(|s| (*s).to_owned()));
        if full == declaration.full {
            Bind::Yes
        } else {
            Bind::Refuse
        }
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

    /// Parameters typed as the struct: `name: [&][mut] [lifetime] [path::]Type`. `Err` when a
    /// parameter type ends in the struct's name but does not resolve to it.
    fn typed_parameters(
        &self,
        params: usize,
        scope: &Scope,
        declaration: &Declaration,
    ) -> Result<BTreeSet<&'a str>, ()> {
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
                if self.word(t) == Some(declaration.ty.as_str()) {
                    match self.bind(&self.path_ending(t), scope, declaration) {
                        Bind::Yes if t + 1 == item_end && name != "self" => {
                            found.insert(name);
                        }
                        Bind::Refuse => return Err(()),
                        _ => {}
                    }
                }
            }
            at = item_end + 1;
        }
        Ok(found)
    }

    /// Whether the function sits directly in `impl Type` or `impl Trait for Type` of the struct.
    fn in_impl_of(&self, fn_token: usize, scope: &Scope, declaration: &Declaration) -> Bind {
        let Some(brace) = self.tokens[fn_token].parent else {
            return Bind::No;
        };
        if !self.punct(brace, "{")
            || brace == 0
            || self.word(brace - 1) != Some(declaration.ty.as_str())
            || !(brace.saturating_sub(12)..brace).any(|i| self.word(i) == Some("impl"))
        {
            return Bind::No;
        }
        self.bind(&self.path_ending(brace - 1), scope, declaration)
    }

    fn redaction_call(&self, i: usize) -> bool {
        self.word(i).is_some_and(|w| {
            let lower = w.to_ascii_lowercase();
            REDACTION_CUES.iter().any(|cue| lower.contains(cue))
        }) && self.punct(i + 1, "(")
            && !(i > 0 && self.word(i - 1) == Some("fn"))
    }

    /// A closed digest form such as `Sha256::digest(`.
    fn known_digest(&self, call: usize) -> bool {
        call >= 2
            && self.punct(call - 1, "::")
            && KNOWN_DIGESTS
                .iter()
                .any(|(path, name)| self.word(call - 2) == Some(path) && self.word(call) == Some(name))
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

    /// Whether `i` sits inside a macro invocation or `macro_rules!` body, which is not expanded.
    fn in_macro(&self, i: usize) -> bool {
        let mut at = i;
        while let Some(parent) = self.tokens[at].parent {
            if parent >= 1 && self.punct(parent - 1, "!")
                || parent >= 2
                    && self.punct(parent - 2, "!")
                    && self.word(parent - 3) == Some("macro_rules")
            {
                return true;
            }
            at = parent;
        }
        false
    }

    /// Whether `ancestor` is a parent group of `i`.
    fn inside(&self, i: usize, ancestor: Option<usize>) -> bool {
        let Some(ancestor) = ancestor else {
            return true;
        };
        let mut at = i;
        while let Some(parent) = self.tokens[at].parent {
            if parent == ancestor {
                return true;
            }
            at = parent;
        }
        false
    }
}

/// One reading function: its receivers, its body and the read evidence.
struct Reader<'w> {
    receivers: BTreeSet<&'w str>,
    /// Locals bound by a `Type { field[: local] }` pattern, with their token.
    patterns: BTreeMap<&'w str, usize>,
    body: (usize, usize),
}

/// The write that reaches a use of a local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Unwritten,
    Pattern,
    Value(usize, usize),
    Ambiguous,
}

struct Walk<'r, 't, 'a> {
    rust: &'r Rust<'t, 'a>,
    reader: &'r Reader<'a>,
    field: &'r str,
    budget: &'r ScanBudget<'r>,
    /// Calls named like a redaction met while tracing the current sink.
    seen: RefCell<BTreeSet<usize>>,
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

    /// The single write of `name` before `at` in the body. Several writes, or one write in a block
    /// that does not enclose `at`, are ambiguous.
    fn single_write(&self, name: &str, at: usize) -> Result<Write, Stop> {
        let rust = self.rust;
        self.budget
            .charge_matches(at.saturating_sub(self.reader.body.0))?;
        let mut writes = Vec::new();
        for j in self.reader.body.0 + 1..at {
            if rust.word(j) != Some(name) || rust.before(j, ".") {
                continue;
            }
            if self.reader.patterns.get(name) == Some(&j) {
                writes.push((j, Write::Pattern));
                continue;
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
                && (let_binding || matches!(rust.text(j.wrapping_sub(1)), ";" | "{" | "}"));
            if assign {
                writes.push((j, Write::Value(eq + 1, rust.expression_end(eq))));
            } else if let_binding {
                // A `let` without a value, assigned later: not followed.
                writes.push((j, Write::Ambiguous));
            }
        }
        Ok(match writes.as_slice() {
            [] => Write::Unwritten,
            [(_, Write::Pattern)] => Write::Pattern,
            [(j, write)] if rust.inside(at, rust.tokens[*j].parent) => *write,
            _ => Write::Ambiguous,
        })
    }

    /// What the value at occurrence `i` carries, given the occurrences' context start `from`.
    fn carried(&self, i: usize, from: usize, depth: usize) -> Result<Carry, Stop> {
        self.budget.charge_matches(1)?;
        let rust = self.rust;
        if self.is_read(i) {
            return Ok(match rust.redaction_around(i, from) {
                Some(call) => {
                    self.seen.borrow_mut().insert(call);
                    Carry::Redacted(BTreeSet::from([(call, depth == 0 && rust.known_digest(call))]))
                }
                None => Carry::Raw,
            });
        }
        let Some(name) = self.local(i) else {
            return Ok(Carry::No);
        };
        if self.reader.receivers.contains(name) {
            // `recv.other_field` reads another field; anything else moves the whole struct.
            return Ok(
                if rust.punct(i + 1, ".")
                    && rust.word(i + 2).is_some()
                    && !rust.punct(i + 3, "(")
                {
                    Carry::No
                } else {
                    Carry::Unknown
                },
            );
        }
        let (start, end) = match self.single_write(name, i)? {
            Write::Unwritten => return Ok(Carry::No),
            // A `Type { field: local }` pattern binds the raw field.
            Write::Pattern => return Ok(Carry::Raw),
            Write::Ambiguous => return Ok(Carry::Unknown),
            Write::Value(start, end) => (start, end),
        };
        if depth >= MAX_DEPTH {
            return Ok(Carry::Unknown);
        }
        let mut carry = Carry::No;
        for j in start..end {
            if self.is_read(j) || self.local(j).is_some_and(|n| n != name) {
                let value = match rust.redaction_around(j, start) {
                    Some(call) => {
                        self.seen.borrow_mut().insert(call);
                        match self.carried(j, start, depth + 1)? {
                            Carry::No => Carry::No,
                            Carry::Unknown => Carry::Unknown,
                            _ => Carry::Redacted(BTreeSet::from([(call, false)])),
                        }
                    }
                    None => self.carried(j, start, depth + 1)?,
                };
                carry = carry.combine(value);
            }
        }
        // Between the write and this use, only read-only methods may touch the local.
        self.budget.charge_matches(i.saturating_sub(end))?;
        for j in end..i {
            if rust.word(j) != Some(name) || rust.before(j, ".") {
                continue;
            }
            if rust.punct(j + 1, ".") {
                if rust.punct(j + 3, "(")
                    && !rust
                        .word(j + 2)
                        .is_some_and(|method| READ_ONLY_METHODS.contains(&method))
                {
                    return Ok(Carry::Unknown);
                }
            } else if matches!(rust.text(j + 1), "+" | "-" | "*" | "|" | "^" | "&")
                && rust.punct(j + 2, "=")
            {
                return Ok(Carry::Unknown);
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
                if carry == Carry::Unknown {
                    break;
                }
            }
        }
        Ok(carry)
    }
}

/// An SQL statement literal: `Ok(Some(..))` when it starts with `INSERT INTO t (cols)` or
/// `UPDATE t SET col =`, `Ok(None)` for a statement that writes nothing, and `Err` when write
/// keywords appear anywhere else in the literal or its columns cannot be read.
fn sql_literal(raw: &str, field: &str) -> Result<Option<SinkKind>, ()> {
    if !raw.starts_with(['"', 'r']) {
        return Ok(None);
    }
    let body = raw.trim_start_matches('r').trim_start_matches('#');
    let body = body.strip_prefix('"').ok_or(())?;
    let lower = body.trim_start().to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let (table, columns, is_insert) = match words.as_slice() {
        ["insert", "into", table, ..] => {
            let rest = lower.strip_prefix("insert").ok_or(())?;
            let rest = &rest[rest.find(table).ok_or(())? + table.len()..];
            let rest = rest.trim_start().strip_prefix('(').ok_or(())?;
            let list = &rest[..rest.find(')').ok_or(())?];
            let columns: Vec<String> = list
                .split(',')
                .map(|c| c.trim().trim_matches('"').to_owned())
                .collect();
            ((*table).to_owned(), columns, true)
        }
        ["update", table, "set", ..] => {
            let rest = &lower[lower.find(" set").ok_or(())? + 4..];
            let rest = rest.split(" where ").next().unwrap_or(rest);
            let columns: Vec<String> = rest
                .split(',')
                .filter_map(|part| part.split('=').next())
                .map(|c| c.trim().trim_matches('"').to_owned())
                .collect();
            ((*table).to_owned(), columns, false)
        }
        _ => {
            let elsewhere = words.windows(2).any(|w| w == ["insert", "into"])
                || words.contains(&"update") && words.contains(&"set");
            return if elsewhere { Err(()) } else { Ok(None) };
        }
    };
    if columns.is_empty() || columns.iter().any(|c| !name_ok(c)) || !name_ok(&table) {
        return Err(());
    }
    let column = columns.iter().any(|c| *c == field.to_ascii_lowercase());
    Ok(Some(if is_insert {
        SinkKind::SqlInsert { table, column }
    } else {
        SinkKind::SqlUpdate { table, column }
    }))
}

type Shape = (SinkKind, Vec<(usize, usize)>);

/// A sink shape at `i`: its kind and the argument ranges its value must reach. `Err` refuses the
/// fact: an SQL literal with write keywords outside its leading verb, or a write built and bound
/// but not executed in the same chain.
fn sink(rust: &Rust<'_, '_>, i: usize, field: &str) -> Result<Option<Shape>, ()> {
    let Some(word) = rust.word(i) else {
        return Ok(None);
    };
    // `[sqlx::]query[_as|_scalar]("INSERT ...")` with the value in a `.bind(...)`, executed.
    if matches!(word, "query" | "query_as" | "query_scalar")
        && rust.punct(i + 1, "(")
        && !rust.before(i, ".")
        && (rust.close(i + 1) == i + 3 || rust.close(i + 1) == i + 4 && rust.punct(i + 3, ","))
        && let Some(literal) = rust.tokens.get(i + 2)
        && matches!(literal.kind, Kind::Literal | Kind::Opaque)
    {
        let Some(kind) = sql_literal(literal.raw, field)? else {
            return Ok(None);
        };
        let mut binds = Vec::new();
        let mut last = None;
        let mut at = rust.next(i + 1);
        while rust.punct(at, ".") && rust.word(at + 1).is_some() && rust.punct(at + 2, "(") {
            if rust.word(at + 1) == Some("bind") {
                binds.push((at + 2, rust.close(at + 2)));
            }
            last = rust.word(at + 1);
            at = rust.next(at + 2);
        }
        if binds.is_empty() {
            return Ok(None);
        }
        let executed = last.is_some_and(|method| EXECUTES.contains(&method))
            && rust.punct(at, ".")
            && rust.word(at + 1) == Some("await");
        return if executed {
            Ok(Some((kind, binds)))
        } else {
            Err(())
        };
    }
    if rust.punct(i + 1, "::")
        && let Some(callee) = rust.word(i + 2)
        && rust.punct(i + 3, "(")
    {
        let args = vec![(i + 3, rust.close(i + 3))];
        if word == "serde_json" && callee.starts_with("to_") && name_ok(callee) {
            return Ok(Some((SinkKind::Serialize(callee.to_owned()), args)));
        }
        if word == "fs" && callee == "write" {
            return Ok(Some((SinkKind::FsWrite("fs::write"), args)));
        }
    }
    if word == "write_all" && rust.before(i, ".") && rust.punct(i + 1, "(") {
        return Ok(Some((SinkKind::WriteAll, vec![(i + 1, rust.close(i + 1))])));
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
                _ => return Ok(None),
            },
            (Some("log"), name) => match name {
                "trace" => "log::trace",
                "debug" => "log::debug",
                "info" => "log::info",
                "warn" => "log::warn",
                "error" => "log::error",
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        return Ok(Some((SinkKind::Log(label), vec![(i + 2, rust.close(i + 2))])));
    }
    Ok(None)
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

/// The reader, `Ok(None)` when the function has no typed read, `Err` to refuse the fact.
fn reader_of<'a>(
    rust: &Rust<'_, 'a>,
    scope: &Scope,
    function: &Function,
    declaration: &Declaration,
    field: &str,
) -> Result<Option<Reader<'a>>, ()> {
    let Some((fn_token, params, body)) = rust.function(function) else {
        return Ok(None);
    };
    let mut receivers = rust.typed_parameters(params, scope, declaration)?;
    let self_param = rust.word(params + 1) == Some("self")
        || rust.punct(params + 1, "&")
            && (rust.word(params + 2) == Some("self")
                || rust.word(params + 2) == Some("mut") && rust.word(params + 3) == Some("self"));
    if self_param {
        match rust.in_impl_of(fn_token, scope, declaration) {
            Bind::Yes => {
                receivers.insert("self");
            }
            Bind::Refuse => return Err(()),
            Bind::No => {}
        }
    }
    // A receiver the body rebinds cannot be followed.
    for i in body.0 + 1..body.1 {
        if let Some(name) = rust.word(i)
            && receivers.contains(name)
            && !rust.before(i, ".")
            && (matches!(rust.word(i.wrapping_sub(1)), Some("let" | "mut" | "ref" | "for"))
                || rust.before(i, "|")
                || rust.punct(i + 1, "@")
                || rust.punct(i + 1, "=>")
                || rust.punct(i + 1, "="))
        {
            return Err(());
        }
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
        let named = parent > 0
            && rust.word(parent - 1) == Some(declaration.ty.as_str())
            && rust.punct(parent, "{");
        let after = rust.next(parent);
        let bound = rust.punct(after, "=") || rust.punct(after, "=>");
        if !named || !bound || !matches!(rust.text(i - 1), "{" | ",") {
            continue;
        }
        match rust.bind(&rust.path_ending(parent - 1), scope, declaration) {
            Bind::Yes => {}
            Bind::Refuse => return Err(()),
            Bind::No => continue,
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
    Ok((!lines.is_empty() && function.lines.iter().any(|line| lines.contains(line)))
        .then_some(reader))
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
        let tokens = syntax::lex(content, budget.token().flag())?;
        budget.charge_matches(tokens.len()).ok()?;
        lexed.insert(path.as_str(), tokens);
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
        // Every indexed use line must still name the field; otherwise the list is stale.
        if !function.lines.iter().all(|line| {
            tokens
                .iter()
                .any(|t| t.line == *line && t.kind == Kind::Word && t.text == field.name)
        }) {
            return None;
        }
        let scope = rust.scope(&function.path)?;
        let Some(reader) = reader_of(&rust, &scope, function, declaration, &field.name).ok()?
        else {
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
            seen: RefCell::new(BTreeSet::new()),
        };
        let reader_at = Site {
            path: function.path.clone(),
            line: rust.line(reader.body.0),
        };
        budget
            .charge_matches(reader.body.1 - reader.body.0)
            .ok()?;
        for i in reader.body.0 + 1..reader.body.1 {
            let shape = sink(&rust, i, &field.name).ok()?;
            // An unexpanded macro body is not live code: a sink shape there refuses the fact.
            if rust.in_macro(i) {
                if shape.is_some() {
                    return None;
                }
                continue;
            }
            let Some((kind, ranges)) = shape else {
                continue;
            };
            budget.charge_matches(1).ok()?;
            walk.seen.borrow_mut().clear();
            let whole = matches!(kind, SinkKind::Serialize(_))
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
            if carry == Carry::Unknown {
                return None;
            }
            if carry == Carry::No && !(whole && declaration.serde_skip.is_some()) {
                continue;
            }
            let site = |call: usize| Site {
                path: function.path.clone(),
                line: rust.line(call),
            };
            let on_path: Vec<(Site, bool)> = match &carry {
                Carry::Redacted(calls) => calls
                    .iter()
                    .map(|&(call, established)| (site(call), established))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            };
            let on: BTreeSet<&Site> = on_path.iter().map(|(s, _)| s).collect();
            let branch: Vec<Site> = walk
                .seen
                .borrow()
                .iter()
                .map(|&call| site(call))
                .filter(|s| !on.contains(s))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            result.sinks.push(Sink {
                at: site(i),
                token: i,
                kind,
                whole,
                reader: function.name.clone(),
                reader_at: reader_at.clone(),
                on_path,
                branch,
            });
        }
    }
    result
        .sinks
        .sort_by(|a, b| (&a.at, a.token).cmp(&(&b.at, b.token)));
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
    for (index, sink) in sinks.iter().enumerate().take(MAX_SINKS) {
        text.literal("Sink: ")?;
        kind_text(&mut text, &sink.kind)?;
        text.literal(" at ")?;
        cite(&mut text, &sink.at, wiki)?;
        let same_line = sinks.iter().filter(|other| other.at == sink.at).count();
        if same_line > 1 {
            let ordinal = sinks[..index].iter().filter(|other| other.at == sink.at).count() + 1;
            text.literal(" (call ")?;
            number(&mut text, ordinal)?;
            text.literal(" of ")?;
            number(&mut text, same_line)?;
            text.literal(" on that line)")?;
        }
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
            text.literal(" omits the field from this serde_json serialization.\n")?;
            continue;
        }
        if sink.on_path.is_empty() {
            text.literal("  On this path: no redaction on this path.\n")?;
        } else if sink.on_path.iter().all(|(_, established)| *established) {
            for (site, _) in &sink.on_path {
                text.literal(
                    "  On this path: every value reaching the sink passed the digest call at ",
                )?;
                cite(&mut text, site, wiki)?;
                text.literal(".\n")?;
            }
        } else {
            for (site, _) in &sink.on_path {
                text.literal("  On this path: a call named like a redaction at ")?;
                cite(&mut text, site, wiki)?;
                text.literal("; that it redacts the value is not established.\n")?;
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
        for site in sink.branch.iter().take(MAX_OTHER) {
            text.literal("  A call named like a redaction at ")?;
            cite(&mut text, site, wiki)?;
            text.literal(" is in another branch of a value that reaches this sink unredacted.\n")?;
        }
        let near: BTreeSet<&Site> = sink
            .on_path
            .iter()
            .map(|(s, _)| s)
            .chain(sink.branch.iter())
            .collect();
        let other: Vec<&Site> = traced
            .redactions
            .iter()
            .filter(|site| !near.contains(site))
            .collect();
        for site in other.iter().take(MAX_OTHER) {
            text.literal("  A call named like a redaction at ")?;
            cite(&mut text, site, wiki)?;
            text.literal(" is not on this sink's traced path.\n")?;
        }
        let more = other.len().saturating_sub(MAX_OTHER) + sink.branch.len().saturating_sub(MAX_OTHER);
        if more > 0 {
            text.literal("  ")?;
            number(&mut text, more)?;
            text.literal(" more call(s) named like a redaction are not listed.\n")?;
        }
    }
    if sinks.len() > MAX_SINKS {
        number(&mut text, sinks.len() - MAX_SINKS)?;
        text.literal(" more sink(s) are not listed.\n")?;
    }
    text.literal("Condition: traced syntactically through ")?;
    number(&mut text, traced.readers)?;
    text.literal(
        " reading function(s) that the index's complete use list names, with receivers whose type path resolves to the struct",
    )?;
    if uses.untraced > 0 {
        text.literal("; ")?;
        number(&mut text, uses.untraced)?;
        text.literal(" other use(s) outside Rust functions were not traced")?;
    }
    text.literal("; a redaction is established only for a known digest call in the sink argument; calls into other functions, whole-body captures and retention after storage are not traced.")?;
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
    // One budget spans both stages: the second gets only what the first left.
    let Ok((Some(declaration), left)) = job
        .blocking(limits, move |budget| {
            (
                prepare(&root_path, &read_field, &observed, budget),
                budget.remaining(),
            )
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
        .blocking(left, move |budget| {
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
        b"data-sinks/3",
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
