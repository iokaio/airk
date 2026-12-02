// SPDX-License-Identifier: Apache-2.0
//! Bearing N5 (decision A37). After an explicit data-handling review that names one Rust struct
//! field, and a completed read of the file that declares it, follow the index's uses of the field
//! into at most six reading functions. A reader counts only with typed evidence whose full type path
//! resolves to the declaring struct: a parameter or `self` in its `impl`. A pattern can locate
//! a field occurrence but does not supply a carried value. An unresolved type or a rebound
//! receiver refuses the whole fact. In each reader, a sink from a closed set (an
//! executed `query(...)` whose SQL statement starts with `INSERT INTO` or `UPDATE .. SET` with the
//! value in a `.bind(...)`, `serde_json::to_*`, a log macro, `fs::write` or `.write_all`) is reached
//! when one of its arguments carries the field, either directly or through the single write of a
//! local. More than one reaching write, a whole-struct value in a local or an unlisted method on a
//! carried local refuses the fact. A sink reports raw input when the trace finds one. Candidate
//! transforms and whole-struct serialization have an unestablished effect. Output is built only
//! from guarded tokens and verified citations.

#[cfg(test)]
mod tests;

use super::behavior::syntax::{self, Kind, Token};
use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, Stop},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
    search::{self, SearchCompleteness},
    text::{TextFormat, code_projection},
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
/// Bytes read across the whole resolution, both stages together.
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
/// Local writes followed back from one sink argument; deeper provenance is unknown.
const MAX_DEPTH: usize = 4;
/// Sinks rendered; the rest are counted.
const MAX_SINKS: usize = 8;
const MAX_TRACE_SINKS: usize = 64;
/// Token visits, occurrence evaluations and candidate sinks charged to one resolution.
const MAX_WORK: usize = 400_000;
/// Calls named like these are candidate transforms only; their effect is not established.
const REDACTION_CUES: [&str; 4] = ["redact", "mask", "hash", "digest"];
/// Methods on a carried local that neither change it nor move it elsewhere.
const READ_ONLY_METHODS: [&str; 12] = [
    "len",
    "is_empty",
    "as_str",
    "as_bytes",
    "as_ref",
    "clone",
    "to_string",
    "to_owned",
    "trim",
    "chars",
    "bytes",
    "iter",
];
/// SQL builder methods that execute the statement when awaited.
const EXECUTES: [&str; 5] = [
    "execute",
    "fetch_one",
    "fetch_optional",
    "fetch_all",
    "fetch",
];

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
/// (with `-` as `_`), then each directory and the file stem. A repository-root crate has a
/// private empty identity, usable from its own `crate::` imports but not as an external name.
/// `lib.rs`, `main.rs` and `mod.rs` add no module segment.
fn module_path(path: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = path.split('/').collect();
    let src = parts.iter().rposition(|part| *part == "src")?;
    let owner = if let Some(parent) = src.checked_sub(1) {
        let owner = parts[parent].replace('-', "_");
        if !name_ok(&owner) {
            return None;
        }
        owner
    } else {
        String::new()
    };
    let mut out = vec![owner];
    let (file, dirs) = parts[src + 1..].split_last()?;
    out.extend(dirs.iter().map(|dir| (*dir).to_owned()));
    let stem = file.strip_suffix(".rs")?;
    if !matches!(stem, "lib" | "main" | "mod") {
        out.push(stem.to_owned());
    }
    out[1..].iter().all(|part| name_ok(part)).then_some(out)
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
}

/// Struct fields named like `field` (in its type when named): the type, the line and whether the
/// struct sits at the file's top level.
fn declarations(
    tokens: &[Token<'_>],
    field: &Field,
    observed: &BTreeSet<u32>,
    budget: &ScanBudget<'_>,
) -> Option<Vec<(String, u32, bool)>> {
    let mut found = Vec::new();
    for item in budget.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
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
            budget.charge_matches(1).ok()?;
            if next.kind == Kind::Punct && matches!(next.text, "{" | ";" | "(") {
                break;
            }
            j = next.close.max(j) + 1;
        }
        if tokens.get(j).is_none_or(|t| t.text != "{") {
            continue;
        }
        let end = tokens[j].close;
        let mut at = j + 1;
        while at < end {
            budget.charge_matches(1).ok()?;
            let t = &tokens[at];
            if t.text == "#" && tokens.get(at + 1).is_some_and(|n| n.text == "[") {
                at = tokens[at + 1].close + 1;
                continue;
            }
            if t.kind == Kind::Word
                && t.text == field.name
                && observed.contains(&t.line)
                && tokens.get(at + 1).is_some_and(|n| n.text == ":")
            {
                if found.len() == 1 {
                    return None;
                }
                found.push((name.text.to_owned(), t.line, token.parent.is_none()));
            }
            at = t.close.max(at) + 1;
        }
    }
    Some(found)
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
    for item in budget.iter(returned) {
        let item = item.ok()?;
        if !rust_path(&item.path) {
            continue;
        }
        if !observations.contains_key(item.path.as_str()) && observations.len() == MAX_READ_PATHS {
            return None;
        }
        observations
            .entry(&item.path)
            .or_default()
            .push(item.clone());
    }
    let mut evidence = Evidence::open(root, budget.token(), read_limits(MAX_READ_PATHS)).ok()?;
    let mut found = Vec::new();
    for entry in budget.iter(observations) {
        let (path, observed) = entry.ok()?;
        let content = evidence.load(path).ok()??;
        let lines = generated::observed_lines(&content, &observed)?;
        let source = code_projection(&content, TextFormat::Rust, budget)?;
        let tokens = syntax::lex_projected(&source, budget)?;
        for item in budget.iter(declarations(&tokens, field, &lines, budget)?) {
            let (ty, line, top) = item.ok()?;
            if !found.is_empty() {
                return None;
            }
            found.push((
                Declaration {
                    path: path.to_owned(),
                    content: Sha256::digest(content.as_bytes()).into(),
                    full: Vec::new(),
                    ty,
                    line,
                },
                top,
            ));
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
fn uses_of(reply: &FindReply, field: &str, budget: &ScanBudget<'_>) -> Option<Uses> {
    let SearchCompleteness::Complete(search) = search::classify(reply, MAX_USES) else {
        return None;
    };
    let reply = search.reply();
    if reply.revision.parse::<RevisionToken>().is_err()
        || reply.query != field
        || !reply.changed.is_empty()
    {
        return None;
    }
    let mut functions: BTreeMap<(String, String, u32, u32), BTreeSet<u32>> = BTreeMap::new();
    let mut untraced = 0;
    for item in budget.iter(&reply.results) {
        let found = item.ok()?;
        if found.kind != FindKind::Uses {
            continue;
        }
        if found.live != Live::Current {
            return None;
        }
        let (Some(name), Some(range)) = (&found.name, &found.range) else {
            untraced += 1;
            continue;
        };
        if !rust_path(&found.path) {
            untraced += 1;
            continue;
        }
        let key = (
            found.path.clone(),
            name.clone(),
            u32::try_from(range.start).ok()?,
            u32::try_from(range.end).ok()?,
        );
        functions
            .entry(key)
            .or_default()
            .insert(u32::try_from(found.line).ok()?);
    }
    let mut files = BTreeSet::new();
    let mut readers = Vec::with_capacity(functions.len());
    for item in budget.iter(functions) {
        let ((path, name, start, end), lines) = item.ok()?;
        if !files.contains(&path) {
            if files.len() == MAX_READER_FILES {
                return None;
            }
            files.insert(path.clone());
        }
        readers.push(Function {
            path,
            name,
            start,
            end,
            lines,
        });
    }
    Some(Uses {
        functions: readers,
        untraced,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Site {
    path: String,
    line: u32,
}

/// What a value reaching a sink carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carry {
    No,
    /// The field may reach the sink, with the effect of the operation unestablished.
    NotEstablished,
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
            (Carry::NotEstablished, Carry::NotEstablished) => Carry::NotEstablished,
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
    /// The serialization call receives the whole typed parameter.
    whole: bool,
    reader: String,
    reader_at: Site,
    raw: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Trace {
    readers: usize,
    sinks: Vec<Sink>,
}

const LOG_MACROS: [&str; 10] = [
    "trace", "debug", "info", "warn", "error", "event", "println", "eprintln", "print", "eprint",
];

/// The token reader over one file.
struct Rust<'t, 'a> {
    tokens: &'t [Token<'a>],
    source: &'a str,
    budget: &'t ScanBudget<'t>,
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

    fn find_index(
        &self,
        range: std::ops::Range<usize>,
        mut matches: impl FnMut(usize) -> bool,
    ) -> Result<Option<usize>, Stop> {
        for item in self.budget.iter(range) {
            let index = item?;
            if matches(index) {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    /// A name inside a grouped assignment or binding pattern has uncertain provenance.
    fn grouped_binding(&self, at: usize, body: usize) -> Result<bool, Stop> {
        let mut parent = self.tokens[at].parent;
        while let Some(group) = parent.filter(|&group| group > body) {
            self.budget.charge_matches(1)?;
            let after = self.next(group);
            if matches!(self.text(after), "=" | "=>" | ":" | "in" | "if")
                || matches!(self.word(group.saturating_sub(1)), Some("let" | "for"))
            {
                return Ok(true);
            }
            parent = self.tokens[group].parent;
        }
        Ok(false)
    }

    /// One use tree from `at` to `end` under `prefix`.
    fn use_tree(
        &self,
        mut at: usize,
        end: usize,
        mut prefix: Vec<String>,
        out: &mut Imports,
    ) -> Result<(), Stop> {
        if self.punct(at, "::") {
            at += 1;
        }
        while at < end {
            self.budget.charge_matches(1)?;
            if self.punct(at, "{") {
                let close = self.close(at);
                let mut item = at + 1;
                while item < close {
                    self.budget.charge_matches(1)?;
                    let next = self
                        .find_index(item..close, |k| {
                            self.punct(k, ",") && self.tokens[k].parent == Some(at)
                        })?
                        .unwrap_or(close);
                    self.use_tree(item, next, prefix.clone(), out)?;
                    item = next + 1;
                }
                return Ok(());
            }
            let Some(word) = self.word(at) else {
                // A glob or a shape this reader does not follow.
                out.glob = true;
                return Ok(());
            };
            if self.punct(at + 1, "::") {
                if prefix.len() == 32 {
                    return Err(Stop::Limit);
                }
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
            return Ok(());
        }
        Ok(())
    }

    fn scope(&self, path: &str) -> Option<Scope> {
        let mut imports = Imports::default();
        let mut declared = BTreeSet::new();
        for item in self.budget.iter(self.tokens.iter().enumerate()) {
            let (i, token) = item.ok()?;
            if token.parent.is_some() || token.opaque || token.kind != Kind::Word {
                continue;
            }
            if token.text == "use" {
                let end = self
                    .find_index(i + 1..self.tokens.len(), |k| {
                        self.punct(k, ";") && self.tokens[k].parent.is_none()
                    })
                    .ok()?
                    .unwrap_or(self.tokens.len());
                self.use_tree(i + 1, end, Vec::new(), &mut imports).ok()?;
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
    fn path_ending(&self, last: usize) -> Result<Vec<&'a str>, Stop> {
        let mut segments = vec![self.text(last)];
        let mut at = last;
        while at >= 2 && self.punct(at - 1, "::") && self.word(at - 2).is_some() {
            self.budget.charge_matches(1)?;
            if segments.len() == 32 {
                return Err(Stop::Limit);
            }
            segments.push(self.text(at - 2));
            at -= 2;
        }
        segments.reverse();
        Ok(segments)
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
        for item in self.budget.iter(rest) {
            let Ok(segment) = item else {
                return Bind::Refuse;
            };
            full.push((*segment).to_owned());
        }
        if full == declaration.full {
            Bind::Yes
        } else {
            Bind::Refuse
        }
    }

    /// `fn name` declared within the indexed lines: its token, parameter group and body.
    fn function(&self, function: &Function) -> Option<(usize, usize, (usize, usize))> {
        let last = self.tokens.len().saturating_sub(1);
        let matches = |k: usize| {
            !self.tokens[k].opaque
                && self.word(k) == Some("fn")
                && self.word(k + 1) == Some(function.name.as_str())
                && (function.start..=function.end).contains(&self.line(k))
        };
        let k = self.find_index(0..last, matches).ok()??;
        if self.find_index(k + 1..last, matches).ok()?.is_some() {
            return None;
        }
        let mut j = k + 2;
        let mut params = None;
        while j < self.tokens.len() {
            self.budget.charge_matches(1).ok()?;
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
            let item_end = self
                .find_index(at..end, |i| {
                    self.punct(i, ",") && self.tokens[i].parent == Some(params)
                })
                .map_err(|_| ())?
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
                    self.budget.charge_matches(1).map_err(|_| ())?;
                    t += 2;
                }
                if self.word(t) == Some(declaration.ty.as_str()) {
                    match self.bind(&self.path_ending(t).map_err(|_| ())?, scope, declaration) {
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
    fn in_impl_of(
        &self,
        fn_token: usize,
        scope: &Scope,
        declaration: &Declaration,
    ) -> Result<Bind, Stop> {
        let Some(brace) = self.tokens[fn_token].parent else {
            return Ok(Bind::No);
        };
        if !self.punct(brace, "{")
            || brace == 0
            || self.word(brace - 1) != Some(declaration.ty.as_str())
            || self
                .find_index(brace.saturating_sub(12)..brace, |i| {
                    self.word(i) == Some("impl")
                })?
                .is_none()
        {
            return Ok(Bind::No);
        }
        Ok(self.bind(&self.path_ending(brace - 1)?, scope, declaration))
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
    fn has_candidate_transform(&self, occurrence: usize, from: usize) -> Result<bool, Stop> {
        let mut at = occurrence;
        while let Some(parent) = self.tokens[at].parent {
            self.budget.charge_matches(1)?;
            if parent < from {
                break;
            }
            if self.punct(parent, "(") && parent > 0 && self.redaction_call(parent - 1) {
                return Ok(true);
            }
            at = parent;
        }
        let mut tail = occurrence + 1;
        while self.punct(tail, ".") && self.word(tail + 1).is_some() {
            self.budget.charge_matches(1)?;
            if self.redaction_call(tail + 1) {
                return Ok(true);
            }
            tail = if self.punct(tail + 2, "(") {
                self.next(tail + 2)
            } else {
                tail + 2
            };
        }
        Ok(false)
    }

    /// The end of the statement or expression that starts after `from` in `from`'s parent.
    fn expression_end(&self, from: usize, budget: &ScanBudget<'_>) -> Result<usize, Stop> {
        let parent = self.tokens[from].parent;
        let limit = parent.map_or(self.tokens.len(), |p| self.close(p));
        let mut at = from + 1;
        while at < limit {
            budget.charge_matches(1)?;
            if self.punct(at, ";") || self.punct(at, ",") && self.tokens[at].parent == parent {
                return Ok(at);
            }
            at = self.next(at);
        }
        Ok(limit)
    }

    /// Whether `i` sits inside a macro invocation or `macro_rules!` body, which is not expanded.
    fn in_macro(&self, i: usize) -> Result<bool, Stop> {
        let mut at = i;
        while let Some(parent) = self.tokens[at].parent {
            self.budget.charge_matches(1)?;
            if parent >= 1 && self.punct(parent - 1, "!")
                || parent >= 2
                    && self.punct(parent - 2, "!")
                    && self.word(parent - 3) == Some("macro_rules")
            {
                return Ok(true);
            }
            at = parent;
        }
        Ok(false)
    }

    /// Whether `ancestor` is a parent group of `i`.
    fn inside(&self, i: usize, ancestor: Option<usize>) -> Result<bool, Stop> {
        let Some(ancestor) = ancestor else {
            return Ok(true);
        };
        let mut at = i;
        while let Some(parent) = self.tokens[at].parent {
            self.budget.charge_matches(1)?;
            if parent == ancestor {
                return Ok(true);
            }
            at = parent;
        }
        Ok(false)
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
    Value(usize, usize),
    Ambiguous,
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

    /// The single write of `name` before `at` in the body. Several writes, or one write in a block
    /// that does not enclose `at`, are ambiguous.
    fn single_write(&self, name: &str, at: usize) -> Result<Write, Stop> {
        let rust = self.rust;
        let mut write = None;
        for step in self.budget.iter(self.reader.body.0 + 1..at) {
            let j = step?;
            if rust.word(j) != Some(name) || rust.before(j, ".") {
                continue;
            }
            if self.reader.patterns.get(name) == Some(&j)
                || rust.grouped_binding(j, self.reader.body.0)?
            {
                // Refuse this source without discarding an independent typed
                // read passed to the same sink.
                return Ok(Write::Unwritten);
            }
            let let_binding = rust.word(j.wrapping_sub(1)) == Some("let") || {
                rust.word(j.wrapping_sub(1)) == Some("mut")
                    && rust.word(j.wrapping_sub(2)) == Some("let")
            };
            let mut eq = j + 1;
            if let_binding && rust.punct(eq, ":") {
                while eq < at && !rust.punct(eq, "=") && !rust.punct(eq, ";") {
                    self.budget.charge_matches(1)?;
                    eq = rust.next(eq);
                }
            }
            let assign = rust.punct(eq, "=")
                && (let_binding || matches!(rust.text(j.wrapping_sub(1)), ";" | "{" | "}"));
            let found = if assign {
                Some(Write::Value(eq + 1, rust.expression_end(eq, self.budget)?))
            } else {
                let_binding.then_some(Write::Ambiguous)
            };
            if let Some(found) = found
                && write.replace((j, found)).is_some()
            {
                return Ok(Write::Ambiguous);
            }
        }
        Ok(match write {
            None => Write::Unwritten,
            Some((j, write)) if rust.inside(at, rust.tokens[j].parent)? => write,
            _ => Write::Ambiguous,
        })
    }

    /// What the value at occurrence `i` carries, given the occurrences' context start `from`.
    fn carried(&self, i: usize, from: usize, depth: usize) -> Result<Carry, Stop> {
        self.budget.charge_matches(1)?;
        let rust = self.rust;
        if self.is_read(i) {
            return Ok(if rust.has_candidate_transform(i, from)? {
                Carry::NotEstablished
            } else {
                Carry::Raw
            });
        }
        let Some(name) = self.local(i) else {
            return Ok(Carry::No);
        };
        if self.reader.receivers.contains(name) {
            // `recv.other_field` reads another field; anything else moves the whole struct.
            return Ok(
                if rust.punct(i + 1, ".") && rust.word(i + 2).is_some() && !rust.punct(i + 3, "(") {
                    Carry::No
                } else {
                    Carry::Unknown
                },
            );
        }
        let (start, end) = match self.single_write(name, i)? {
            Write::Unwritten => return Ok(Carry::No),
            Write::Ambiguous => return Ok(Carry::Unknown),
            Write::Value(start, end) => (start, end),
        };
        if depth >= MAX_DEPTH {
            return Ok(Carry::Unknown);
        }
        let mut carry = Carry::No;
        for step in self.budget.iter(start..end) {
            let j = step?;
            if self.is_read(j) || self.local(j).is_some_and(|n| n != name) {
                let value = self.carried(j, start, depth + 1)?;
                let value = if value == Carry::Raw && rust.has_candidate_transform(j, start)? {
                    Carry::NotEstablished
                } else {
                    value
                };
                carry = carry.combine(value);
            }
        }
        // Between the write and this use, only read-only methods may touch the local.
        for step in self.budget.iter(end..i) {
            let j = step?;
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
        for step in self.budget.iter(range.0..range.1) {
            let i = step?;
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
fn sql_literal(raw: &str, field: &str, budget: &ScanBudget<'_>) -> Result<Option<SinkKind>, ()> {
    if raw.len() > 4096 {
        return Err(());
    }
    budget.charge_bytes(raw.len()).map_err(|_| ())?;
    if !raw.starts_with(['"', 'r']) {
        return Ok(None);
    }
    let body = raw.trim_start_matches('r').trim_start_matches('#');
    let body = body.strip_prefix('"').ok_or(())?;
    let lower = body.trim_start().to_ascii_lowercase();
    let mut words = Vec::new();
    for item in budget.iter(lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))) {
        let word = item.map_err(|_| ())?;
        if !word.is_empty() {
            if words.len() == 256 {
                return Err(());
            }
            words.push(word);
        }
    }
    let (table, columns, is_insert) = match words.as_slice() {
        ["insert", "into", table, ..] => {
            let rest = lower.strip_prefix("insert").ok_or(())?;
            let rest = &rest[rest.find(table).ok_or(())? + table.len()..];
            let rest = rest.trim_start().strip_prefix('(').ok_or(())?;
            (*table, &rest[..rest.find(')').ok_or(())?], true)
        }
        ["update", table, "set", ..] => {
            let rest = &lower[lower.find(" set").ok_or(())? + 4..];
            (*table, rest.split(" where ").next().unwrap_or(rest), false)
        }
        _ => {
            let (mut update, mut set) = (false, false);
            let mut previous = "";
            for item in budget.iter(words) {
                let word = item.map_err(|_| ())?;
                if previous == "insert" && word == "into" {
                    return Err(());
                }
                update |= word == "update";
                set |= word == "set";
                previous = word;
            }
            return if update && set { Err(()) } else { Ok(None) };
        }
    };
    if !name_ok(table) {
        return Err(());
    }
    let requested = field.to_ascii_lowercase();
    let mut column = false;
    for item in budget.iter(columns.split(',').enumerate()) {
        let (index, name) = item.map_err(|_| ())?;
        if index == 64 {
            return Err(());
        }
        let name = if is_insert {
            name
        } else {
            name.split('=').next().ok_or(())?
        };
        let name = name.trim().trim_matches('"');
        if !name_ok(name) {
            return Err(());
        }
        column |= name == requested;
    }
    let table = table.to_owned();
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
    // A query on the SQLx root, with the value in a `.bind(...)`, executed.
    if matches!(word, "query" | "query_as" | "query_scalar")
        && rust.punct(i + 1, "(")
        && rust.before(i, "::")
        && i >= 2
        && rust.word(i - 2) == Some("sqlx")
        && !rust.before(i - 2, "::")
        && (rust.close(i + 1) == i + 3 || rust.close(i + 1) == i + 4 && rust.punct(i + 3, ","))
        && let Some(literal) = rust.tokens.get(i + 2)
        && matches!(literal.kind, Kind::Literal | Kind::Opaque)
    {
        let Some(kind) = sql_literal(literal.raw, field, rust.budget)? else {
            return Ok(None);
        };
        let mut binds = Vec::new();
        let mut last = None;
        let mut at = rust.next(i + 1);
        while rust.punct(at, ".") && rust.word(at + 1).is_some() && rust.punct(at + 2, "(") {
            rust.budget.charge_matches(1).map_err(|_| ())?;
            if rust.word(at + 1) == Some("bind") {
                if binds.len() == 32 {
                    return Err(());
                }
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
        if word == "serde_json"
            && !rust.before(i, "::")
            && callee.starts_with("to_")
            && name_ok(callee)
        {
            return Ok(Some((SinkKind::Serialize(callee.to_owned()), args)));
        }
        if word == "fs"
            && callee == "write"
            && i >= 2
            && rust.before(i, "::")
            && rust.word(i - 2) == Some("std")
            && !rust.before(i - 2, "::")
        {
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
        if module.is_some() && rust.before(i - 2, "::") {
            return Ok(None);
        }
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
        return Ok(Some((
            SinkKind::Log(label),
            vec![(i + 2, rust.close(i + 2))],
        )));
    }
    Ok(None)
}

/// A serializer whose single argument is exactly a typed parameter (`&param` or `param`).
fn whole_argument(rust: &Rust<'_, '_>, args: (usize, usize), receivers: &BTreeSet<&str>) -> bool {
    let first = args.0 + 1;
    let one = match args.1.saturating_sub(first) {
        1 => first,
        2 if rust.punct(first, "&") => first + 1,
        _ => return false,
    };
    rust.word(one).is_some_and(|word| receivers.contains(word))
}

/// The reader, `Ok(None)` when the function has no typed read, `Err` to refuse the fact.
fn reader_of<'a>(
    rust: &Rust<'_, 'a>,
    scope: &Scope,
    function: &Function,
    declaration: &Declaration,
    field: &str,
) -> Result<Option<Reader<'a>>, ()> {
    let body = rust.function(function);
    rust.budget.checkpoint().map_err(|_| ())?;
    let Some((fn_token, params, body)) = body else {
        return Ok(None);
    };
    // A generic parameter can bind the same spelling as the imported struct.
    if rust
        .find_index(fn_token + 2..params, |i| {
            rust.word(i) == Some(declaration.ty.as_str())
        })
        .map_err(|_| ())?
        .is_some()
    {
        return Err(());
    }
    let mut receivers = rust.typed_parameters(params, scope, declaration)?;
    let self_param = rust.word(params + 1) == Some("self")
        || rust.punct(params + 1, "&")
            && (rust.word(params + 2) == Some("self")
                || rust.word(params + 2) == Some("mut") && rust.word(params + 3) == Some("self"));
    if self_param {
        match rust
            .in_impl_of(fn_token, scope, declaration)
            .map_err(|_| ())?
        {
            Bind::Yes => {
                receivers.insert("self");
            }
            Bind::Refuse => return Err(()),
            Bind::No => {}
        }
    }
    // The outer signature proves these receivers. Check closure parameters
    // inside the body without treating that signature as another binding.
    if !receivers.is_empty()
        && rust
            .find_index(body.0 + 1..body.1, |i| rust.punct(i, "|"))
            .map_err(|_| ())?
            .is_some()
    {
        let start = super::text::span_range(rust.source, rust.tokens[body.0].raw)
            .ok_or(())?
            .end;
        let end = super::text::span_range(rust.source, rust.tokens[body.1].raw)
            .ok_or(())?
            .start;
        for name in rust.budget.iter(&receivers) {
            if syntax::name_shadowed(&rust.source[start..end], name.map_err(|_| ())?, rust.budget)
                .ok_or(())?
            {
                return Err(());
            }
        }
    }
    // A receiver the body rebinds cannot be followed.
    for item in rust.budget.iter(body.0 + 1..body.1) {
        let i = item.map_err(|_| ())?;
        if let Some(name) = rust.word(i)
            && receivers.contains(name)
            && !rust.before(i, ".")
            && (matches!(
                rust.word(i.wrapping_sub(1)),
                Some("let" | "mut" | "ref" | "for")
            ) || rust.before(i, "|")
                || rust.punct(i + 1, "@")
                || rust.punct(i + 1, "=>")
                || rust.punct(i + 1, "=")
                || rust.grouped_binding(i, body.0).map_err(|_| ())?)
        {
            return Err(());
        }
    }
    // `Type { field[: local], .. }` patterns of a `let` or a match arm.
    let mut patterns = BTreeMap::new();
    for item in rust.budget.iter(body.0 + 1..body.1) {
        let i = item.map_err(|_| ())?;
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
        match rust.bind(
            &rust.path_ending(parent - 1).map_err(|_| ())?,
            scope,
            declaration,
        ) {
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
    // At least one indexed line must still hold a typed read or pattern.
    for item in rust.budget.iter(reader.patterns.values()) {
        if function.lines.contains(&rust.line(*item.map_err(|_| ())?)) {
            return Ok(Some(reader));
        }
    }
    let found = rust
        .find_index(body.0 + 1..body.1, |i| {
            function.lines.contains(&rust.line(i))
                && rust.word(i) == Some(field)
                && rust.before(i, ".")
                && !rust.punct(i + 1, "(")
                && i >= 2
                && rust
                    .word(i - 2)
                    .is_some_and(|recv| reader.receivers.contains(recv))
                && !rust.before(i - 2, ".")
        })
        .map_err(|_| ())?;
    Ok(found.map(|_| reader))
}

/// The struct's field read through typed evidence in the indexed readers, and its sinks.
fn trace(
    evidence: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    field: &Field,
    declaration: &Declaration,
    uses: &Uses,
) -> Option<Trace> {
    let mut contents = BTreeMap::new();
    let paths = std::iter::once(declaration.path.as_str())
        .chain(uses.functions.iter().map(|f| f.path.as_str()));
    for item in budget.iter(paths) {
        let path = item.ok()?;
        if !contents.contains_key(path) {
            let text = evidence.load(path).ok()??;
            if path == declaration.path {
                let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
                if digest != declaration.content {
                    return None;
                }
            }
            let source = code_projection(&text, TextFormat::Rust, budget)?;
            contents.insert(path.to_owned(), (text, source));
        }
    }
    let mut lexed = BTreeMap::new();
    for item in budget.iter(&contents) {
        let (path, (_, source)) = item.ok()?;
        let tokens = syntax::lex_projected(source, budget)?;
        lexed.insert(path.as_str(), tokens);
    }
    let mut result = Trace::default();
    let mut shadowed = BTreeMap::new();
    for entry in budget.iter(&uses.functions) {
        let function = entry.ok()?;
        let tokens = lexed.get(function.path.as_str())?;
        let (source, projection) = contents.get(&function.path)?;
        let rust = Rust {
            tokens,
            source: projection.as_str(),
            budget,
        };
        // The lexical index also returns matching string keys. Check that they are
        // still present, without treating them as typed field reads.
        let mut current = BTreeSet::new();
        for step in budget.iter(tokens) {
            let token = step.ok()?;
            if token.text == field.name && matches!(token.kind, Kind::Word | Kind::Literal) {
                current.insert(token.line);
            }
        }
        if !function.lines.is_subset(&current) {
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
        };
        let reader_at = Site {
            path: function.path.clone(),
            line: rust.line(reader.body.0),
        };
        for step in budget.iter(reader.body.0 + 1..reader.body.1) {
            let i = step.ok()?;
            let shape = sink(&rust, i, &field.name).ok()?;
            // An unexpanded macro body is not live code: a sink shape there refuses the fact.
            if rust.in_macro(i).ok()? {
                if shape.is_some() {
                    return None;
                }
                continue;
            }
            let Some((kind, ranges)) = shape else {
                continue;
            };
            budget.charge_matches(1).ok()?;
            let name = match &kind {
                SinkKind::SqlInsert { .. } | SinkKind::SqlUpdate { .. } => Some("sqlx"),
                SinkKind::Serialize(_) => Some("serde_json"),
                SinkKind::FsWrite(_) => Some("std"),
                SinkKind::Log(label) => {
                    Some(label.split_once("::").map_or(*label, |(root, _)| root))
                }
                SinkKind::WriteAll => None,
            };
            if let Some(name) = name {
                let key = (function.path.as_str(), name);
                let hidden = if let Some(hidden) = shadowed.get(&key) {
                    *hidden
                } else {
                    let hidden = syntax::name_shadowed(source, name, budget)?;
                    shadowed.insert(key, hidden);
                    hidden
                };
                if hidden {
                    return None;
                }
            }
            let whole = matches!(kind, SinkKind::Serialize(_))
                && ranges.len() == 1
                && whole_argument(&rust, ranges[0], &reader.receivers);
            let carry = if whole {
                // A whole argument leaves the selected field's serialization unsettled.
                Carry::NotEstablished
            } else {
                let mut carry = Carry::No;
                for range in budget.iter(ranges) {
                    carry = carry.combine(walk.reach(range.ok()?).ok()?);
                }
                carry
            };
            if carry == Carry::Unknown {
                return None;
            }
            if carry == Carry::No {
                continue;
            }
            if result.sinks.len() == MAX_TRACE_SINKS {
                return None;
            }
            result.sinks.push(Sink {
                at: Site {
                    path: function.path.clone(),
                    line: rust.line(i),
                },
                token: i,
                kind,
                whole,
                reader: function.name.clone(),
                reader_at: reader_at.clone(),
                raw: carry == Carry::Raw,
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
    budget: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut sinks = Vec::with_capacity(traced.sinks.len());
    let mut totals = BTreeMap::new();
    for item in budget.iter(&traced.sinks) {
        let sink = item.ok()?;
        if name_ok(&sink.reader) {
            *totals.entry(&sink.at).or_insert(0) += 1;
            sinks.push(sink);
        }
    }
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
    let mut ordinals = BTreeMap::new();
    for item in budget.iter(sinks.iter().take(MAX_SINKS)) {
        let sink = item.ok()?;
        text.literal("Sink: ")?;
        kind_text(&mut text, &sink.kind)?;
        text.literal(" at ")?;
        cite(&mut text, &sink.at, wiki)?;
        let same_line = totals[&sink.at];
        if same_line > 1 {
            let ordinal = ordinals.entry(&sink.at).or_insert(0);
            *ordinal += 1;
            text.literal(" (call ")?;
            number(&mut text, *ordinal)?;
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
        text.literal(if sink.raw {
            "  On this path: raw.\n"
        } else {
            "  On this path: not established.\n"
        })?;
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
    text.literal("; calls into other functions, whole-body captures and retention after storage are not traced.")?;
    Some(text)
}

async fn index_uses(
    cx: &Context<'_>,
    index: &str,
    field: &str,
    deadline: Instant,
) -> Option<FindReply> {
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
    search::decode_reply(super::tool_reply(&result, FIND_SCHEMA)?)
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
    let Ok(Some(reply)) = job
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
            let uses = uses_of(&reply, &field.name, budget)?;
            let traced = trace(&mut evidence, budget, &field, &declaration, &uses)?;
            let text = render(
                &field,
                &declaration,
                &uses,
                &traced,
                wording.max_bytes,
                wording.wiki,
                budget,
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
