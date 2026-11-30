// SPDX-License-Identifier: Apache-2.0
use super::{Direction, ScanBudget, identifier};
use crate::service_runtime::agent_hooks::behavior::syntax::{self as rust, Kind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

const MAX_TOKENS: usize = 32_768;
const MAX_DEPTH: usize = 64;
const MAX_METHODS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    CSharp,
    Rust,
}

impl Language {
    pub(super) fn of(path: &str) -> Option<Self> {
        if path.ends_with(".cs") {
            Some(Self::CSharp)
        } else if path.ends_with(".rs") {
            Some(Self::Rust)
        } else {
            None
        }
    }

    pub(super) fn index_name(self) -> &'static str {
        match self {
            Self::CSharp => "csharp",
            Self::Rust => "rust",
        }
    }
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    line: u32,
    parent: Option<usize>,
    pair: usize,
    visible: bool,
}

fn csharp<'a>(text: &'a str, budget: &ScanBudget<'_>) -> Option<Vec<Token<'a>>> {
    let bytes = text.as_bytes();
    let mut tokens: Vec<Token<'a>> = Vec::new();
    let mut stack = Vec::new();
    let mut i = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let mut line = 1;
    let mut conditional = 0usize;
    while i < bytes.len() {
        if budget.token().checkpoint().is_err() || tokens.len() >= MAX_TOKENS {
            return None;
        }
        let start = i;
        let at = line;
        let rest = &bytes[i..];
        let mut value = "";
        match rest[0] {
            b'\n' => {
                line += 1;
                i += 1;
                continue;
            }
            b if b.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'#' if text[..i].rsplit('\n').next()?.trim().is_empty() => {
                let end = text[i..].find('\n').map_or(bytes.len(), |end| i + end);
                match text[i + 1..end].split_whitespace().next()? {
                    "if" => conditional += 1,
                    "endif" => conditional = conditional.checked_sub(1)?,
                    "elif" | "else" if conditional == 0 => return None,
                    _ => {}
                }
                i = end;
                continue;
            }
            b'/' if rest.starts_with(b"//") => {
                i += text[i..].find('\n').unwrap_or(rest.len());
                continue;
            }
            b'/' if rest.starts_with(b"/*") => {
                let end = i + 2 + text[i + 2..].find("*/")?;
                line +=
                    u32::try_from(bytes[i..end].iter().filter(|&&b| b == b'\n').count()).ok()?;
                i = end + 2;
                continue;
            }
            b'$' if rest.starts_with(b"$\"") || rest.starts_with(b"$@\"") => return None,
            b'@' if rest.starts_with(b"@$\"") => return None,
            b'"' if rest.starts_with(b"\"\"\"") => return None,
            b'"' | b'\'' | b'@' if rest[0] != b'@' || rest.starts_with(b"@\"") => {
                let verbatim = rest[0] == b'@';
                let delimiter = if verbatim { b'"' } else { rest[0] };
                i += if verbatim { 2 } else { 1 };
                loop {
                    if budget.token().checkpoint().is_err() {
                        return None;
                    }
                    match *bytes.get(i)? {
                        byte if byte == delimiter => {
                            i += 1;
                            if !verbatim || bytes.get(i) != Some(&delimiter) {
                                break;
                            }
                            i += 1;
                        }
                        b'\\' if !verbatim => i += 2,
                        b'\n' if verbatim => {
                            line += 1;
                            i += 1;
                        }
                        b'\n' => return None,
                        _ => i += 1,
                    }
                }
            }
            b if b.is_ascii_alphanumeric() || b == b'_' => {
                i += rest
                    .iter()
                    .position(|b| !b.is_ascii_alphanumeric() && *b != b'_')
                    .unwrap_or(rest.len());
                value = &text[start..i];
            }
            _ => {
                i += if [b"=>", b"::", b"==", b"!="]
                    .iter()
                    .any(|p| rest.starts_with(*p))
                {
                    2
                } else {
                    text[i..].chars().next()?.len_utf8()
                };
                value = &text[start..i];
            }
        }
        let pos = tokens.len();
        let parent = stack.last().copied();
        let pair = if let Some(close) = ["}", ")", "]"].iter().position(|s| *s == value) {
            let open: usize = stack.pop()?;
            if tokens[open].text != ["{", "(", "["][close] {
                return None;
            }
            tokens[open].pair = pos;
            open
        } else {
            if ["{", "(", "["].contains(&value) {
                if stack.len() >= MAX_DEPTH {
                    return None;
                }
                stack.push(pos);
            }
            pos
        };
        tokens.push(Token {
            text: value,
            line: at,
            parent,
            pair,
            visible: conditional == 0,
        });
    }
    (stack.is_empty() && conditional == 0).then_some(tokens)
}

fn rust_tokens<'a>(text: &'a str, budget: &ScanBudget<'_>) -> Option<Vec<Token<'a>>> {
    let original = rust::lex(text, budget.token().flag())?;
    let mut tokens = Vec::with_capacity(original.len());
    let mut opaque_until = 0;
    for item in budget.iter(original.iter().enumerate()) {
        let (i, token) = item.ok()?;
        let code = matches!(token.kind, Kind::Word | Kind::Punct);
        if i >= opaque_until && code && token.close > i {
            let word = |back| {
                i.checked_sub(back)
                    .and_then(|j| original.get(j))
                    .map(|t| t.text)
            };
            if word(1) == Some("!") || word(2) == Some("!") && word(3) == Some("macro_rules") {
                opaque_until = token.close + 1;
            }
        }
        tokens.push(Token {
            text: if code { token.text } else { "" },
            line: token.line,
            parent: token.parent,
            pair: token.close,
            visible: i >= opaque_until,
        });
    }
    Some(tokens)
}

#[derive(Clone, Copy)]
pub(super) struct Label<'a> {
    pub(super) owner: Option<&'a str>,
    pub(super) name: &'a str,
}

#[derive(Clone, Copy)]
pub(super) struct Arm<'a> {
    pub(super) tag: Label<'a>,
    pub(super) line: u32,
    pub(super) end_line: u32,
    pub(super) direction: Direction,
    method: usize,
}

struct Method<'a> {
    name: &'a str,
    owner: Option<&'a str>,
    scope: Option<usize>,
    line: u32,
    argc: usize,
    variadic: bool,
    body: Range<usize>,
    public: bool,
    test: bool,
}

#[derive(Clone, Copy)]
struct Call<'a> {
    name: &'a str,
    at: usize,
    argc: usize,
}

pub(super) struct Source<'a> {
    lang: Language,
    tokens: Vec<Token<'a>>,
    types: BTreeMap<usize, &'a str>,
    methods: Vec<Method<'a>>,
    calls: Vec<Vec<Call<'a>>>,
}

impl<'a> Source<'a> {
    pub(super) fn parse(lang: Language, text: &'a str, budget: &ScanBudget<'_>) -> Option<Self> {
        budget.charge_bytes(text.len()).ok()?;
        let tokens = match lang {
            Language::CSharp => csharp(text, budget)?,
            Language::Rust => rust_tokens(text, budget)?,
        };
        budget.charge_matches(tokens.len()).ok()?;
        let mut source = Self {
            lang,
            tokens,
            types: BTreeMap::new(),
            methods: Vec::new(),
            calls: Vec::new(),
        };
        source.index(budget)?;
        Some(source)
    }

    fn at(&self, at: usize) -> &'a str {
        self.tokens
            .get(at)
            .filter(|token| token.visible)
            .map_or("", |token| token.text)
    }

    fn next(&self, at: usize) -> usize {
        self.tokens[at].pair.max(at) + 1
    }

    fn before(&self, at: usize) -> &'a str {
        self.at(at.wrapping_sub(1))
    }

    fn header_start(
        &self,
        mut at: usize,
        scope: Option<usize>,
        budget: &ScanBudget<'_>,
    ) -> Option<usize> {
        while at > 0 && Some(at - 1) != scope && budget.token().checkpoint().is_ok() {
            if matches!(self.at(at - 1), ";" | "}") && self.tokens[at - 1].parent == scope {
                break;
            }
            // A closing brace belongs to its own group, so look at the opening token's parent.
            if self.at(at - 1) == "}" && self.tokens[self.tokens[at - 1].pair].parent == scope {
                break;
            }
            at -= 1;
        }
        budget.token().checkpoint().is_ok().then_some(at)
    }

    fn index(&mut self, budget: &ScanBudget<'_>) -> Option<()> {
        for item in budget.iter(0..self.tokens.len()) {
            let at = item.ok()?;
            if matches!(self.at(at), "class" | "struct" | "record" | "enum")
                && identifier(self.at(at + 1))
                && let Some(open) = (at + 2..self.tokens.len())
                    .take(32)
                    .find(|&i| matches!(self.at(i), "{" | ";" | "(" | "="))
                && self.at(open) == "{"
            {
                self.types.insert(open, self.at(at + 1));
            }
        }
        for item in budget.iter(1..self.tokens.len()) {
            let at = item.ok()?;
            if self.at(at) != "(" || !identifier(self.before(at)) || !self.tokens[at].visible {
                continue;
            }
            let name = at - 1;
            let close = self.tokens[at].pair;
            let scope = self.tokens[at].parent;
            let owner = scope.and_then(|scope| self.types.get(&scope)).copied();
            let body = match self.lang {
                Language::CSharp if owner.is_some() && self.at(close + 1) == "{" => close + 1,
                Language::Rust if self.before(name) == "fn" => {
                    let Some(body) = (close + 1..self.tokens.len()).take(64).find(|&i| {
                        self.tokens[i].parent == scope && matches!(self.at(i), "{" | ";")
                    }) else {
                        continue;
                    };
                    if self.at(body) != "{" {
                        continue;
                    }
                    body
                }
                _ => continue,
            };
            let header = self.header_start(name, scope, budget)?..name;
            let public = header
                .clone()
                .any(|i| matches!(self.at(i), "pub" | "public"));
            let test = header.clone().any(|i| {
                matches!(
                    self.at(i),
                    "Fact" | "Theory" | "Test" | "TestMethod" | "test"
                ) && self.before(i) == "["
                    && self.at(i + 1) == "]"
            });
            let argc = self.argc(at + 1..close, budget)?;
            let variadic = self.lang == Language::CSharp
                && (at + 1..close)
                    .any(|i| self.tokens[i].parent == Some(at) && self.at(i) == "params");
            let body = body + 1..self.tokens[body].pair;
            self.methods.push(Method {
                owner,
                scope,
                name: self.at(name),
                line: self.tokens[name].line,
                argc,
                variadic,
                body,
                public,
                test,
            });
            if self.methods.len() > MAX_METHODS {
                return None;
            }
        }
        for method in &self.methods {
            self.calls
                .push(self.collect_calls(method.body.clone(), budget)?);
        }
        Some(())
    }

    fn argc(&self, args: Range<usize>, budget: &ScanBudget<'_>) -> Option<usize> {
        let mut pos = args.start;
        let mut count = usize::from(!args.is_empty());
        while pos < args.end {
            if budget.token().checkpoint().is_err() {
                return None;
            }
            if self.at(pos) == "," && pos + 1 < args.end {
                count += 1;
            }
            pos = self.next(pos);
        }
        Some(count)
    }

    fn collect_calls(&self, span: Range<usize>, budget: &ScanBudget<'_>) -> Option<Vec<Call<'a>>> {
        let mut calls = Vec::new();
        for item in budget.iter(span) {
            let at = item.ok()?;
            let name = self.at(at);
            if identifier(name) && self.at(at + 1) == "(" {
                let argc = self.argc(at + 2..self.tokens[at + 1].pair, budget)?;
                calls.push(Call { name, at, argc });
            }
        }
        Some(calls)
    }

    fn local_call(&self, source: usize, call: Call<'a>) -> Option<usize> {
        if matches!(self.before(call.at), "." | "::")
            && !matches!(self.at(call.at.wrapping_sub(2)), "this" | "Self" | "self")
        {
            return None;
        }
        let candidates = self.methods.iter().enumerate().filter(|(_, method)| {
            method.scope == self.methods[source].scope && method.name == call.name
        });
        let mut exact = candidates
            .clone()
            .filter(|(_, method)| method.argc == call.argc);
        if let Some((id, _)) = exact.next() {
            return exact.next().is_none().then_some(id);
        }
        let mut found = candidates
            .filter(|(_, method)| method.variadic && call.argc >= method.argc.saturating_sub(1));
        let (id, _) = found.next()?;
        found.next().is_none().then_some(id)
    }

    pub(super) fn arms(&self, budget: &ScanBudget<'_>) -> Option<Vec<Arm<'a>>> {
        let mut arms = Vec::new();
        let switch = if self.lang == Language::Rust {
            "match"
        } else {
            "switch"
        };
        let mut method = 0;
        for at in 0..self.tokens.len() {
            if budget.token().checkpoint().is_err() {
                return None;
            }
            if self.at(at) != switch {
                continue;
            }
            while self.methods.get(method).is_some_and(|m| at >= m.body.end) {
                method += 1;
            }
            if !self
                .methods
                .get(method)
                .is_some_and(|m| m.body.contains(&at) && !m.test)
            {
                continue;
            }
            let (discriminator, open) = if self.lang == Language::Rust {
                let Some(open) = (at + 1..self.tokens.len()).take(32).find(|&i| {
                    self.tokens[i].parent == self.tokens[at].parent && self.at(i) == "{"
                }) else {
                    continue;
                };
                (at + 1..open, open)
            } else if self.at(at + 1) == "(" {
                let end = self.tokens[at + 1].pair;
                (at + 2..end, end + 1)
            } else {
                continue;
            };
            if self.at(open) != "{" || !discriminator.clone().any(|i| code_selector(self.at(i))) {
                continue;
            }
            let mut first = open + 1;
            let end = self.tokens[open].pair;
            let mut pos = first;
            while pos < end {
                if budget.token().checkpoint().is_err() {
                    return None;
                }
                if self.tokens[pos].visible {
                    if self.lang == Language::CSharp && matches!(self.at(pos), "case" | "default") {
                        self.add_arm(method, first..pos, &mut arms, budget)?;
                        first = pos;
                    } else if self.lang == Language::Rust && self.at(pos) == "," {
                        self.add_arm(method, first..pos, &mut arms, budget)?;
                        first = pos + 1;
                    }
                }
                pos = self.next(pos);
            }
            self.add_arm(method, first..end, &mut arms, budget)?;
        }
        Some(arms)
    }

    fn add_arm(
        &self,
        method: usize,
        span: Range<usize>,
        arms: &mut Vec<Arm<'a>>,
        budget: &ScanBudget<'_>,
    ) -> Option<()> {
        let (start, delimiter) = if self.lang == Language::Rust {
            (span.start, "=>")
        } else if self.at(span.start) == "case" {
            (span.start + 1, ":")
        } else {
            return Some(());
        };
        let Some(end) = (start..span.end).take(4).find(|&i| self.at(i) == delimiter) else {
            return Some(());
        };
        let tag = match end - start {
            1 if identifier(self.at(start)) || byte(self.at(start)).is_some() => Label {
                owner: None,
                name: self.at(start),
            },
            3 if identifier(self.at(start))
                && matches!(self.at(start + 1), "." | "::")
                && identifier(self.at(start + 2)) =>
            {
                Label {
                    owner: Some(self.at(start)),
                    name: self.at(start + 2),
                }
            }
            _ => return Some(()),
        };
        let mut directions = BTreeSet::new();
        for call in &self.calls[method] {
            if budget.token().checkpoint().is_err() {
                return None;
            }
            if (end + 1..span.end).contains(&call.at) {
                directions.extend(Direction::of(call.name));
            }
        }
        if let Some(direction) = directions.pop_first()
            && directions.is_empty()
            && tag.name != "_"
        {
            arms.push(Arm {
                tag,
                line: self.tokens[start].line,
                end_line: self.tokens[span.end.saturating_sub(1)].line,
                direction,
                method,
            });
        }
        Some(())
    }

    /// Public entry points in the same type/module, reached through unique direct calls.
    pub(super) fn entries(
        &self,
        arm: Arm<'_>,
        budget: &ScanBudget<'_>,
    ) -> Option<(BTreeSet<&'a str>, BTreeSet<&'a str>)> {
        let mut chain = BTreeSet::from([arm.method]);
        for _ in 0..4 {
            let mut parents = BTreeSet::new();
            for (id, calls) in self.calls.iter().enumerate() {
                if budget.token().checkpoint().is_err() {
                    return None;
                }
                if !chain.contains(&id)
                    && !self.methods[id].test
                    && calls.iter().any(|&call| {
                        budget.token().checkpoint().is_ok()
                            && self
                                .local_call(id, call)
                                .is_some_and(|target| chain.contains(&target))
                    })
                {
                    parents.insert(id);
                }
            }
            if parents.is_empty() {
                break;
            }
            chain.extend(parents);
        }
        let mut names = BTreeSet::new();
        let mut versions = BTreeSet::new();
        for &id in &chain {
            if budget.token().checkpoint().is_err() {
                return None;
            }
            let method = &self.methods[id];
            if method.public && Direction::of(method.name) == Some(arm.direction) {
                names.insert(method.name);
                for call in &self.calls[id] {
                    if call.name == method.name
                        && self
                            .local_call(id, *call)
                            .is_some_and(|target| target != id && chain.contains(&target))
                    {
                        let end = self.tokens[call.at + 1].pair;
                        for i in call.at + 2..end {
                            if budget.token().checkpoint().is_err() {
                                return None;
                            }
                            if super::version(self.at(i))
                                && matches!(self.before(i), "." | "::")
                                && self.at(i + 1) == ")"
                                && self.before(i - 1).to_ascii_lowercase().ends_with("version")
                            {
                                versions.insert(self.at(i));
                            }
                        }
                    }
                }
            }
        }
        (!names.is_empty() && budget.token().checkpoint().is_ok()).then_some((names, versions))
    }

    pub(super) fn owner(&self, arm: Arm<'_>) -> Option<&'a str> {
        self.methods[arm.method].owner
    }

    pub(super) fn constants(&self, tag: Label<'_>, budget: &ScanBudget<'_>) -> Option<Vec<u8>> {
        let mut found = Vec::new();
        for item in budget.iter(self.tokens.iter().enumerate()) {
            let (i, token) = item.ok()?;
            if self.at(i) != tag.name {
                continue;
            }
            if self.lang == Language::Rust
                && tag.owner.is_none()
                && token.parent.is_none()
                && self.before(i) == "const"
                && self.at(i + 1) == ":"
                && self.at(i + 2) == "u8"
                && self.at(i + 3) == "="
                && self.at(i + 5) == ";"
                && let Some(value) = byte(self.at(i + 4))
            {
                found.push(value);
                continue;
            }
            if self.at(i + 1) != "=" {
                continue;
            }
            let Some(value) = byte(self.at(i + 2)) else {
                continue;
            };
            if !matches!(self.at(i + 3), ";" | "," | "}") {
                continue;
            }
            let owner = token.parent.and_then(|p| self.types.get(&p).copied());
            let declared = self.before(i) == "byte" && self.at(i.wrapping_sub(2)) == "const"
                || self.lang == Language::Rust
                    && owner.is_some()
                    && matches!(self.before(i), "," | "{");
            if declared && tag.owner.is_none_or(|expected| owner == Some(expected)) {
                found.push(value);
            }
        }
        Some(found)
    }

    fn fixture_literal(&self, span: Range<usize>, code: u8, budget: &ScanBudget<'_>) -> bool {
        for at in span.clone() {
            if budget.token().checkpoint().is_err() {
                return false;
            }
            let token = self.at(at);
            if byte(token) != Some(code) {
                continue;
            }
            if self.lang == Language::CSharp
                && self.at(at.wrapping_sub(3)) == "("
                && self.at(at.wrapping_sub(2)) == "byte"
                && self.before(at) == ")"
                && self.tokens[at].parent.is_some_and(|p| {
                    self.at(p) == "(" && self.before(p) == "Write" && self.tokens[p].pair == at + 1
                })
            {
                return true;
            }
            let Some(open) = self.tokens[at].parent else {
                continue;
            };
            let array = self.at(open) == "[" && self.lang == Language::Rust
                || self.at(open) == "{"
                    && self.lang == Language::CSharp
                    && self.before(open) == "]"
                    && self.at(open.wrapping_sub(3)) == "byte"
                    && self.at(open.wrapping_sub(4)) == "new";
            if array
                && self.tokens[open].pair < span.end
                && (open + 1..self.tokens[open].pair).all(|i| {
                    budget.token().checkpoint().is_ok()
                        && (self.at(i) == "," || byte(self.at(i)).is_some())
                })
            {
                return true;
            }
        }
        false
    }

    fn calls_entry(
        &self,
        method: usize,
        entry: &BTreeSet<String>,
        owner: Option<&str>,
        module: &str,
        budget: &ScanBudget<'_>,
    ) -> bool {
        self.calls[method].iter().any(|call| {
            if budget.token().checkpoint().is_err() || !entry.contains(call.name) {
                return false;
            }
            let Some(owner) = owner else {
                if self.before(call.at) == "::" {
                    return self.at(call.at.wrapping_sub(2)) == module;
                }
                if self.before(call.at) == "." || self.methods.iter().any(|m| m.name == call.name) {
                    return false;
                }
                // A bare Rust call must have a matching explicit import. An identically
                // named decoder imported from a different module is competing evidence.
                let mut imports = self.tokens.iter().enumerate().filter(|(i, _)| {
                    let i = *i;
                    budget.token().checkpoint().is_ok()
                        && self.at(i) == call.name
                        && self.at(i + 1) == ";"
                        && self.before(i) == "::"
                });
                return imports.next().is_some_and(|(i, _)| {
                    self.at(i.wrapping_sub(2)) == module
                        && (self.at(i.wrapping_sub(3)) == "use"
                            || self.at(i.wrapping_sub(3)) == "::"
                                && self.at(i.wrapping_sub(5)) == "use")
                }) && imports.next().is_none();
            };
            if self.before(call.at) != "." {
                return false;
            }
            let receiver = self.at(call.at.wrapping_sub(2));
            if receiver == owner {
                return true;
            }
            // Require the receiver to be constructed as that codec type in this method.
            let mut bindings = self.methods[method]
                .body
                .clone()
                .take_while(|&i| i < call.at)
                .filter(|&i| {
                    budget.token().checkpoint().is_ok()
                        && self.at(i) == receiver
                        && self.at(i + 1) == "="
                });
            bindings.next().is_some_and(|i| {
                self.at(i + 2) == "new" && self.at(i + 3) == owner && self.at(i + 4) == "("
            }) && bindings.next().is_none()
        })
    }

    pub(super) fn fixtures(
        &self,
        code: u8,
        decode: &BTreeSet<String>,
        encode: &BTreeSet<String>,
        owner: Option<&str>,
        module: &str,
        budget: &ScanBudget<'_>,
    ) -> Option<Vec<(u32, Direction)>> {
        let mut sites = Vec::new();
        for item in budget.iter(self.methods.iter().enumerate()) {
            let (id, method) = item.ok()?;
            if !method.test || !self.fixture_literal(method.body.clone(), code, budget) {
                continue;
            }
            let helpers: Vec<_> = self.calls[id]
                .iter()
                .filter_map(|&call| self.local_call(id, call))
                .collect();
            let reaches = |entries| {
                self.calls_entry(id, entries, owner, module, budget)
                    || helpers.iter().any(|&helper| {
                        !self.methods[helper].test
                            && self.calls_entry(helper, entries, owner, module, budget)
                    })
            };
            let direction = if reaches(decode) {
                Direction::Decode
            } else if reaches(encode) {
                Direction::Encode
            } else {
                continue;
            };
            sites.push((method.line, direction));
        }
        budget.token().checkpoint().is_ok().then_some(sites)
    }
}

fn code_selector(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "tag" | "kind" | "code" | "opcode" | "type" | "version" | "variant"
    ) || lower.contains("version")
        || lower.ends_with("tag")
        || lower.ends_with("typecode")
        || lower.ends_with("typebyte")
        || lower.ends_with("type_code")
        || lower.ends_with("type_byte")
}

pub(super) fn byte(text: &str) -> Option<u8> {
    let text = text.strip_suffix("u8").unwrap_or(text);
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok();
    }
    text.parse().ok()
}
