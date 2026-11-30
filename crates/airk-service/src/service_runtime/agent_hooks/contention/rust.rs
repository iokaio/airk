// SPDX-License-Identifier: Apache-2.0
//! Bounded Rust syntax needed to connect SQL literals to an executor and tests.

use super::super::budget::ScanBudget;
use std::collections::BTreeMap;
use std::ops::Range;

const MAX_TOKENS: usize = 48_000;
const MAX_NESTING: usize = 72;
const MAX_FUNCTIONS: usize = 512;
const MAX_WORD_BYTES: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Symbol,
    Literal,
    Opaque,
}

#[derive(Clone, Copy)]
struct Token<'a> {
    value: &'a str,
    kind: Kind,
    line: u32,
    last_line: u32,
    group: usize,
    parent: Option<usize>,
    opaque: bool,
}

fn raw_head(source: &[u8]) -> Option<(usize, usize, bool)> {
    let (rest, plain) = if let Some(rest) = source.strip_prefix(b"r") {
        (rest, true)
    } else {
        (
            source
                .strip_prefix(b"br")
                .or_else(|| source.strip_prefix(b"cr"))?,
            false,
        )
    };
    let hashes = rest.iter().take_while(|&&byte| byte == b'#').count();
    (hashes <= 255 && rest.get(hashes) == Some(&b'"')).then_some((
        source.len() - rest.len() + hashes + 1,
        hashes,
        plain,
    ))
}

fn char_end(source: &str, quote: usize) -> Option<usize> {
    let rest = source.get(quote + 1..)?;
    let first = rest.chars().next()?;
    if first == '\n' || first == '\'' {
        return None;
    }
    let width = if first != '\\' {
        first.len_utf8()
    } else if rest.starts_with("\\u{") {
        rest.find('}')? + 1
    } else if rest.starts_with("\\x") {
        4
    } else {
        2
    };
    (rest.as_bytes().get(width) == Some(&b'\'')).then_some(quote + width + 2)
}

pub(super) struct Source<'a> {
    tokens: Vec<Token<'a>>,
    functions: Vec<Function<'a>>,
    constants: BTreeMap<(Option<usize>, &'a str), Option<usize>>,
    scan: &'a ScanBudget<'a>,
}

impl<'a> Source<'a> {
    pub(super) fn parse(source: &'a str, scan: &'a ScanBudget<'a>) -> Option<Self> {
        let bytes = source.as_bytes();
        let mut tokens: Vec<Token<'a>> = Vec::new();
        let mut opens: Vec<usize> = Vec::new();
        let (mut i, mut line) = (0, 1);
        while i < bytes.len() {
            scan.charge_matches(1).ok()?;
            if tokens.len() >= MAX_TOKENS {
                return None;
            }
            let start = i;
            let first_line = line;
            let rest = &bytes[i..];
            if rest[0].is_ascii_whitespace() {
                line += u32::from(rest[0] == b'\n');
                i += 1;
                continue;
            }
            if rest.starts_with(b"//") {
                i += rest
                    .iter()
                    .position(|&byte| byte == b'\n')
                    .unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with(b"/*") {
                i += 2;
                let mut depth = 1;
                while depth != 0 {
                    scan.token().checkpoint().ok()?;
                    match bytes.get(i..i + 2)? {
                        b"/*" => {
                            depth += 1;
                            if depth > MAX_NESTING {
                                return None;
                            }
                            i += 2;
                        }
                        b"*/" => {
                            depth -= 1;
                            i += 2;
                        }
                        _ => {
                            line += u32::from(bytes[i] == b'\n');
                            i += 1;
                        }
                    }
                }
                continue;
            }
            let (kind, value) = if let Some((prefix, hashes, plain)) = raw_head(rest) {
                i += prefix;
                let begin = i;
                loop {
                    scan.token().checkpoint().ok()?;
                    let byte = *bytes.get(i)?;
                    line += u32::from(byte == b'\n');
                    i += 1;
                    if byte == b'"'
                        && bytes
                            .get(i..i + hashes)
                            .is_some_and(|suffix| suffix.iter().all(|&b| b == b'#'))
                    {
                        let end = i - 1;
                        i += hashes;
                        break if plain {
                            (Kind::Literal, &source[begin..end])
                        } else {
                            (Kind::Opaque, "")
                        };
                    }
                }
            } else if rest[0] == b'"' || rest.starts_with(b"b\"") || rest.starts_with(b"c\"") {
                let mut plain = rest[0] == b'"';
                i += if plain { 1 } else { 2 };
                let begin = i;
                while *bytes.get(i)? != b'"' {
                    scan.token().checkpoint().ok()?;
                    if bytes[i] == b'\\' {
                        plain = false;
                        i += 1;
                    }
                    line += u32::from(*bytes.get(i)? == b'\n');
                    i += 1;
                }
                let value = &source[begin..i];
                i += 1;
                if plain {
                    (Kind::Literal, value)
                } else {
                    (Kind::Opaque, "")
                }
            } else if (rest[0] == b'\'' || rest.starts_with(b"b'"))
                && let Some(end) = char_end(source, i + usize::from(rest[0] == b'b'))
            {
                i = end;
                (Kind::Opaque, "")
            } else if rest[0].is_ascii_alphanumeric() || rest[0] == b'_' || !rest[0].is_ascii() {
                i += source[i..]
                    .char_indices()
                    .find_map(|(j, ch)| {
                        (!(ch.is_alphanumeric() || ch == '_' || !ch.is_ascii())).then_some(j)
                    })
                    .unwrap_or(rest.len());
                if i - start > MAX_WORD_BYTES {
                    return None;
                }
                (Kind::Word, &source[start..i])
            } else {
                i += if rest.starts_with(b"::") || rest.starts_with(b"->") {
                    2
                } else {
                    1
                };
                (Kind::Symbol, &source[start..i])
            };
            let parent = opens.last().copied();
            let pos = tokens.len();
            let opaque = parent.is_some_and(|p| tokens[p].opaque)
                || matches!(value, "{" | "(" | "[")
                    && (tokens.last().is_some_and(|prev| {
                        prev.value == "!"
                            && tokens.get(pos.saturating_sub(2)).is_some_and(|name| {
                                name.value != "assert" && name.value != "assert_eq"
                            })
                    }) || pos >= 3
                        && tokens[pos - 3].value == "macro_rules"
                        && tokens[pos - 2].value == "!");
            let group = if kind == Kind::Symbol && matches!(value, ")" | "]" | "}") {
                let open = opens.pop()?;
                if !matches!(
                    (tokens[open].value, value),
                    ("(", ")") | ("[", "]") | ("{", "}")
                ) {
                    return None;
                }
                tokens[open].group = pos;
                open
            } else {
                if kind == Kind::Symbol && matches!(value, "(" | "[" | "{") {
                    if opens.len() >= MAX_NESTING {
                        return None;
                    }
                    opens.push(pos);
                }
                pos
            };
            tokens.push(Token {
                value,
                kind,
                line: first_line,
                last_line: line,
                group,
                parent,
                opaque,
            });
        }
        if !opens.is_empty() {
            return None;
        }
        let mut parsed = Self {
            tokens,
            functions: Vec::new(),
            constants: BTreeMap::new(),
            scan,
        };
        for item in scan.iter(0..parsed.tokens.len()) {
            let i = item.ok()?;
            if let Some(function) = parsed.function(i) {
                if parsed.functions.len() == MAX_FUNCTIONS {
                    return None;
                }
                parsed.functions.push(function);
            }
            if let Some((scope, name, value)) = parsed.constant(i) {
                parsed
                    .constants
                    .entry((scope, name))
                    .and_modify(|old| *old = None)
                    .or_insert(Some(value));
            }
        }
        scan.charge_matches(0).ok()?;
        Some(parsed)
    }

    // An exhausted scan is sticky. No evidence can be admitted after a scan stops.
    fn indices(&self, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        self.scan.iter(range).map_while(Result::ok)
    }

    fn is(&self, i: usize, value: &str) -> bool {
        self.tokens.get(i).is_some_and(|token| {
            matches!(token.kind, Kind::Word | Kind::Symbol) && token.value == value
        })
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|token| token.kind == Kind::Word)
            .map(|token| token.value)
    }

    fn literal(&self, i: usize) -> Option<&Token<'a>> {
        self.tokens
            .get(i)
            .filter(|token| token.kind == Kind::Literal)
    }

    fn next(&self, i: usize) -> usize {
        self.tokens[i].group.max(i) + 1
    }

    fn top_any(&self, mut i: usize, end: usize, needles: &[&str]) -> Option<usize> {
        while i < end {
            self.scan.charge_matches(1).ok()?;
            if needles.iter().any(|needle| self.is(i, needle)) {
                return Some(i);
            }
            i = self.next(i);
        }
        None
    }

    fn attr_test(&self, mut i: usize) -> bool {
        while let Some(prev) = i.checked_sub(1) {
            if matches!(
                self.tokens[prev].value,
                "pub" | "async" | "unsafe" | "const"
            ) {
                i = prev;
            } else if self.is(prev, "]") {
                let open = self.tokens[prev].group;
                if open == 0 || !self.is(open - 1, "#") {
                    return false;
                }
                let name = self.top_any(open + 1, prev, &["("]).unwrap_or(prev);
                if self.is(name - 1, "test") {
                    return true;
                }
                i = open - 1;
            } else {
                return false;
            }
        }
        false
    }

    fn header_start(&self, at: usize) -> Option<usize> {
        let mut i = at;
        while let Some(prev) = i.checked_sub(1) {
            self.scan.charge_matches(1).ok()?;
            if matches!(self.tokens[prev].value, "{" | "}" | ";")
                && self.tokens[prev].kind == Kind::Symbol
            {
                break;
            }
            i = if self.is(prev, "]") || self.is(prev, ")") {
                self.tokens[prev].group
            } else {
                prev
            };
        }
        Some(i)
    }

    fn conditional(&self, start: usize, end: usize, allow_test: bool) -> bool {
        self.indices(start..end).any(|i| {
            self.is(i, "#")
                && self.is(i + 1, "[")
                && matches!(self.word(i + 2), Some("cfg" | "cfg_attr"))
                && !(allow_test
                    && self.is(i + 2, "cfg")
                    && self.is(i + 3, "(")
                    && self.is(i + 4, "test")
                    && self.is(i + 5, ")")
                    && self.is(i + 6, "]"))
        })
    }

    fn function(&self, i: usize) -> Option<Function<'a>> {
        let token = self.tokens.get(i)?;
        if token.opaque || !self.is(i, "fn") {
            return None;
        }
        let name = self.word(i + 1)?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return None;
        }
        let params = self.top_any(i + 2, self.tokens.len(), &["(", ";", "{", "}"])?;
        if !self.is(params, "(") {
            return None;
        }
        let open = self.top_any(self.next(params), self.tokens.len(), &["{", ";", "}"])?;
        if !self.is(open, "{") || self.tokens[open].parent != token.parent {
            return None;
        }
        let test = self.attr_test(i);
        if self.conditional(self.header_start(i)?, i, test) {
            return None;
        }
        let mut container = token.parent;
        while let Some(parent) = container {
            let start = self.header_start(parent)?;
            if self.conditional(start, parent, test) {
                return None;
            }
            container = self.tokens[parent].parent;
        }
        Some(Function {
            name,
            line: token.line,
            open,
            end: self.tokens[open].group,
            container: token.parent,
            test,
        })
    }

    pub(super) fn functions(&self) -> impl Iterator<Item = &Function<'a>> {
        self.functions.iter()
    }

    fn constant(&self, i: usize) -> Option<(Option<usize>, &'a str, usize)> {
        let token = self.tokens.get(i)?;
        if token.opaque || !self.is(i, "const") || !self.is(i + 2, ":") {
            return None;
        }
        let name = self.word(i + 1)?;
        let equals = self.top_any(i + 3, self.tokens.len(), &["=", ";", "{", "}"])?;
        if self.is(equals, "=")
            && self.is(equals + 2, ";")
            && self.literal(equals + 1).is_some()
            && !self.conditional(self.header_start(i)?, i, false)
        {
            Some((token.parent, name, equals + 1))
        } else {
            None
        }
    }

    fn impl_owner(&self, function: &Function<'_>) -> Option<String> {
        let container = function.container?;
        let parent = self.tokens[container].parent;
        let i = self
            .indices(self.header_start(container)?..container)
            .find(|&i| self.tokens[i].parent == parent && self.is(i, "impl"))?;
        let mut start = i + 1;
        if let Some(last_for) = (start..container).rev().find(|&j| self.is(j, "for")) {
            start = last_for + 1;
        }
        let name = self.member_path(start, container, "::")?;
        if start + name.split("::").count() * 2 - 1 != container {
            return None;
        }
        if name.starts_with("crate::") {
            return Some(name);
        }
        let mut modules = Vec::new();
        let mut current = parent;
        while let Some(block) = current {
            let at = block.checked_sub(2)?;
            if !self.is(at, "mod") {
                return None;
            }
            modules.push(self.word(at + 1)?);
            current = self.tokens[block].parent;
        }
        modules.reverse();
        modules.push(&name);
        Some(modules.join("::"))
    }

    fn member_path(&self, start: usize, end: usize, sep: &str) -> Option<String> {
        if start >= end {
            return None;
        }
        let mut result = self.word(start)?.to_owned();
        let mut i = start + 1;
        while i < end && self.is(i, sep) && self.word(i + 1).is_some() {
            result.push_str(sep);
            result.push_str(self.word(i + 1)?);
            i += 2;
        }
        Some(result)
    }

    fn pool_and_tx(&self, f: &Function<'_>) -> Option<(String, String)> {
        let mut candidates = self.indices(f.open + 1..f.end).filter_map(|i| {
            if self.tokens[i].parent != Some(f.open)
                || !self.is(i, "let")
                || !self.is(i + 1, "mut")
                || !self.is(i + 3, "=")
                || !self.is(i + 4, "self")
            {
                return None;
            }
            let tx = self.word(i + 2)?;
            let path = self.member_path(i + 4, f.end, ".")?;
            let pool = path.strip_suffix(".begin")?;
            let open = i + 4 + path.split('.').count() * 2 - 1;
            if !self.is(open, "(") || self.next(open) != open + 2 || !self.is(open + 3, "await") {
                return None;
            }
            Some((pool.to_owned(), tx.to_owned()))
        });
        let one = candidates.next()?;
        candidates.next().is_none().then_some(one)
    }

    fn tx_changes(&self, f: &Function<'_>, name: &str) -> bool {
        let rebindings = self
            .indices(f.open + 1..f.end)
            .filter(|&i| self.is(i, name) && self.is(i + 1, "=") && !self.is(i + 2, "="))
            .count();
        rebindings != 1
    }

    fn checked_await(&self, await_at: usize, end: usize) -> bool {
        let mut after = await_at + 1;
        if self.is(after, ".") && self.is(after + 1, "map_err") && self.is(after + 2, "(") {
            after = self.next(after + 2);
        }
        self.is(after, "?") || after == end
    }

    pub(super) fn owner(&self, f: &Function<'_>, executed_on: &str) -> Option<Owner> {
        if f.test {
            return None;
        }
        let implementation = self.impl_owner(f)?;
        if let Some((pool, tx)) = self.pool_and_tx(f)
            && executed_on == tx
            && !self.tx_changes(f, &tx)
        {
            return Some(Owner {
                implementation,
                pool,
                transaction: Some(tx),
            });
        }
        executed_on.starts_with("self.").then(|| Owner {
            implementation,
            pool: executed_on.to_owned(),
            transaction: None,
        })
    }

    pub(super) fn in_function_body(&self, f: &Function<'_>, at: usize) -> bool {
        self.tokens[at].parent == Some(f.open)
    }

    pub(super) fn committed_after(&self, f: &Function<'_>, owner: &Owner, after: usize) -> bool {
        let Some(tx) = &owner.transaction else {
            return true;
        };
        self.indices(after..f.end).any(|i| {
            self.tokens[i].parent == Some(f.open)
                && self.is(i, tx)
                && self.is(i + 1, ".")
                && self.is(i + 2, "commit")
                && self.is(i + 3, "(")
                && self.next(i + 3) == i + 5
                && self.is(i + 5, ".")
                && self.is(i + 6, "await")
                && self.checked_await(i + 6, f.end)
        })
    }

    pub(super) fn forwards_to(&self, f: &Function<'_>, target: &Function<'_>) -> bool {
        if f.container != target.container {
            return false;
        }
        let mut i = f.open + 1;
        if self.is(i, "return") {
            i += 1;
        }
        if !self.is(i, "self")
            || !self.is(i + 1, ".")
            || !self.is(i + 2, target.name)
            || !self.is(i + 3, "(")
        {
            return false;
        }
        let after = self.next(i + 3);
        self.is(after, ".")
            && self.is(after + 1, "await")
            && (after + 2 == f.end || after + 3 == f.end && self.is(after + 2, ";"))
    }

    fn query_token(&self, i: usize, f: &Function<'_>) -> Option<&Token<'a>> {
        if let Some(literal) = self.literal(i) {
            return Some(literal);
        }
        let name = self.word(i)?;
        let module = self.tokens.get(f.container?)?.parent;
        // The unqualified constant must be declared in this module, and may not
        // share its name with a parameter or a local binding.
        let opening = self.tokens[f.open].parent;
        let f_head = self
            .indices(self.header_start(f.open)?..f.open)
            .find(|&j| self.is(j, "fn") && self.tokens[j].parent == opening)?;
        let used_again = self
            .indices(f_head..f.end)
            .any(|j| j != i && self.is(j, name));
        if used_again {
            return None;
        }
        self.literal(self.constants.get(&(module, name)).copied().flatten()?)
    }

    fn previous_binding(&self, f: &Function<'_>, i: usize) -> Option<&'a str> {
        let start = (f.open + 1..i).rev().find(|&j| {
            self.tokens[j].parent == self.tokens[i].parent
                && matches!(self.tokens[j].value, "let" | ";")
        })?;
        (self.is(start, "let") && self.is(i - 1, "="))
            .then(|| self.word(start + 1))
            .flatten()
    }

    fn bind(&self, mut start: usize, end: usize) -> Bind {
        while start < end && matches!(self.tokens[start].value, "&" | "*") {
            start += 1;
        }
        if let Some(receiver) = self.word(start).filter(|_| self.is(start + 1, "."))
            && matches!(self.word(start + 2), Some("get" | "try_get"))
            && let Some(open) = self.top_any(start + 3, end, &["("])
            && self.next(open) == end
            && self.next(open) == open + 3
            && let Some(column) = self.literal(open + 1)
            && column.value.len() <= MAX_WORD_BYTES
        {
            return Bind::Column {
                receiver: receiver.to_owned(),
                column: column.value.to_owned(),
            };
        }
        if let Some(path) = self.member_path(start, end, ".")
            && start + path.split('.').count() * 2 - 1 == end
        {
            return Bind::Path(path);
        }
        Bind::Unknown
    }

    fn query(&self, f: &Function<'_>, i: usize) -> Option<Query<'a>> {
        if self.tokens[i].opaque
            || !self.is(i, "sqlx")
            || !self.is(i + 1, "::")
            || !matches!(
                self.word(i + 2),
                Some("query" | "query_as" | "query_scalar")
            )
            || !self.is(i + 3, "(")
        {
            return None;
        }
        let sql = self.query_token(i + 4, f)?;
        let mut next = self.next(i + 3);
        if !matches!(next - i, 6 | 7) {
            return None;
        }
        let mut binds = Vec::new();
        loop {
            if !self.is(next, ".") || !self.is(next + 2, "(") {
                return None;
            }
            let method = self.word(next + 1)?;
            let open = next + 2;
            let close = self.tokens[open].group;
            if method == "bind" {
                if binds.len() == 32 {
                    return None;
                }
                binds.push(self.bind(open + 1, close));
                next = close + 1;
                continue;
            }
            if !matches!(
                method,
                "execute" | "fetch_one" | "fetch_optional" | "fetch_all"
            ) || !self.is(close + 1, ".")
                || !self.is(close + 2, "await")
            {
                return None;
            }
            let mut arg = open + 1;
            if !self.is(arg, "&") {
                return None;
            }
            arg += 1;
            if self.is(arg, "mut") {
                arg += 1;
            }
            if self.is(arg, "*") {
                arg += 1;
            }
            let executor = self.member_path(arg, close, ".")?;
            if arg + executor.split('.').count() * 2 - 1 != close {
                return None;
            }
            let direct = self.literal(i + 4).is_some();
            return Some(Query {
                sql: sql.value,
                line: if direct {
                    sql.line
                } else {
                    self.tokens[i].line
                },
                last_line: if direct {
                    sql.last_line
                } else {
                    self.tokens[i].line
                },
                start: i,
                end: close + 1,
                binds,
                executor,
                result: self.previous_binding(f, i),
                checked: self.checked_await(close + 2, f.end),
            });
        }
    }

    pub(super) fn queries(&self, f: &Function<'_>) -> Vec<Query<'a>> {
        self.indices(f.open + 1..f.end)
            .filter_map(|i| self.query(f, i))
            .take(33)
            .collect()
    }

    pub(super) fn has_unresolved_protection(&self, f: &Function<'_>, verified: &[&str]) -> bool {
        self.indices(f.open + 1..f.end).any(|i| {
            self.literal(i).is_some_and(|token| {
                super::sql::protection_marker(token.value) && !verified.contains(&token.value)
            })
        })
    }

    fn awaited_collection(
        &self,
        f: &Function<'_>,
        spawn: usize,
        collection: &str,
    ) -> Option<(usize, usize)> {
        self.indices(spawn..f.end).find_map(|i| {
            let handle = self.word(i + 1)?;
            if !self.is(i, "for")
                || !self.is(i + 2, "in")
                || !self.is(i + 3, collection)
                || !self.is(i + 4, "{")
            {
                return None;
            }
            let end = self.next(i + 4);
            self.indices(i + 5..end)
                .any(|j| self.is(j, handle) && self.is(j + 1, ".") && self.is(j + 2, "await"))
                .then_some((i + 5, end))
        })
    }

    fn awaited_set(
        &self,
        f: &Function<'_>,
        spawn: usize,
        receiver: &str,
    ) -> Option<(usize, usize)> {
        let declared = self.indices(f.open + 1..spawn).any(|i| {
            self.is(i, "let")
                && self.is(i + 1, "mut")
                && self.is(i + 2, receiver)
                && self.is(i + 3, "=")
                && self.top_any(i + 4, spawn, &[";"]).is_some_and(|end| {
                    self.indices(i + 4..end).any(|j| {
                        self.is(j, "JoinSet")
                            && self.is(j + 1, "::")
                            && self.is(j + 2, "new")
                            && self.is(j + 3, "(")
                    })
                })
        });
        if !declared {
            return None;
        }
        self.indices(spawn..f.end).find_map(|i| {
            if !self.is(i, receiver)
                || !self.is(i + 1, ".")
                || !self.is(i + 2, "join_next")
                || !self.is(i + 3, "(")
                || !self.is(i + 6, "await")
            {
                return None;
            }
            let open = self.top_any(i + 7, f.end, &["{"])?;
            Some((open + 1, self.next(open)))
        })
    }

    fn assertion_after(
        &self,
        f: &Function<'_>,
        joined: (usize, usize),
        receiver: Option<&str>,
        binding: Option<&str>,
    ) -> bool {
        let (join_start, join_end) = joined;
        self.indices(join_end..f.end).any(|i| {
            if self.tokens[i].opaque
                || !matches!(self.word(i), Some("assert" | "assert_eq"))
                || !self.is(i + 1, "!")
                || !self.is(i + 2, "(")
            {
                return false;
            }
            let close = self.tokens[i + 2].group;
            let end = self.top_any(i + 3, close, &[","]).unwrap_or(close);
            self.indices(i + 3..end)
                .filter_map(|j| self.word(j))
                .any(|name| {
                    binding == Some(name)
                        || self.indices(join_start..join_end).any(|j| {
                            self.is(j, name)
                                && ((self.is(j + 1, "+") && self.is(j + 2, "="))
                                    || (self.is(j + 1, "=") && !self.is(j + 2, "=")))
                        })
                        || receiver.is_some_and(|receiver| {
                            self.indices(join_end..i).any(|j| {
                                if !self.is(j, "let")
                                    || !self.is(j + 1, name)
                                    || !self.is(j + 2, "=")
                                    || !self.is(j + 3, receiver)
                                    || !self.is(j + 4, ".")
                                {
                                    return false;
                                }
                                self.top_any(j + 5, i, &[";"]).is_some_and(|end| {
                                    self.indices(j + 5..end).any(|at| self.is(at, "await"))
                                })
                            })
                        })
                })
        })
    }

    pub(super) fn witness(&self, f: &Function<'_>, aliases: &[String]) -> bool {
        if !f.test {
            return false;
        }
        let is_call = |i| aliases.iter().any(|name| self.is(i, name)) && self.is(i + 1, "(");
        self.indices(f.open + 1..f.end).any(|i| {
            if self.tokens[i].opaque
                || !matches!(self.word(i), Some("spawn" | "join_all" | "try_join_all"))
                || !self.is(i + 1, "(")
            {
                return false;
            }
            let end = self.next(i + 1);
            let Some(call) = self
                .indices(i + 2..end)
                .find(|&at| !self.tokens[at].opaque && is_call(at))
            else {
                return false;
            };
            let receiver = call
                .checked_sub(2)
                .and_then(|at| self.is(at + 1, ".").then(|| self.word(at)).flatten());
            if !self.is(i, "spawn") {
                if !self.is(end, ".") || !self.is(end + 1, "await") {
                    return false;
                }
                let mut first = i;
                while first >= 2 && self.is(first - 1, "::") && self.word(first - 2).is_some() {
                    first -= 2;
                }
                let until = self.top_any(end + 2, f.end, &[";"]).unwrap_or(end + 2);
                return self.assertion_after(
                    f,
                    (until, until),
                    receiver,
                    self.previous_binding(f, first),
                );
            }
            let joined = if let Some(qualifier) = i.checked_sub(2)
                && self.is(qualifier + 1, "::")
                && (self.is(qualifier, "tokio")
                    || qualifier >= 2
                        && self.is(qualifier, "task")
                        && self.is(qualifier - 1, "::")
                        && self.is(qualifier - 2, "tokio"))
            {
                self.tokens[i].parent.and_then(|open| {
                    if open < 3 || !self.is(open - 1, "push") || !self.is(open - 2, ".") {
                        return None;
                    }
                    self.awaited_collection(f, end, self.word(open - 3)?)
                })
            } else {
                i.checked_sub(2).and_then(|at| {
                    if !self.is(at + 1, ".") {
                        return None;
                    }
                    self.awaited_set(f, i, self.word(at)?)
                })
            };
            joined.is_some_and(|join| self.assertion_after(f, join, receiver, None))
        })
    }
}

#[derive(Clone)]
pub(super) struct Function<'a> {
    pub name: &'a str,
    pub line: u32,
    open: usize,
    end: usize,
    container: Option<usize>,
    test: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Bind {
    Path(String),
    Column { receiver: String, column: String },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owner {
    pub implementation: String,
    pub pool: String,
    pub transaction: Option<String>,
}

impl Owner {
    pub(super) fn same_boundary(&self, other: &Self) -> bool {
        self.implementation == other.implementation
            && self.pool == other.pool
            && self.transaction.is_some() == other.transaction.is_some()
    }

    pub(super) fn transaction(&self) -> bool {
        self.transaction.is_some()
    }
}

pub(super) struct Query<'a> {
    pub sql: &'a str,
    pub line: u32,
    pub last_line: u32,
    pub start: usize,
    pub end: usize,
    pub binds: Vec<Bind>,
    pub executor: String,
    pub result: Option<&'a str>,
    pub checked: bool,
}
