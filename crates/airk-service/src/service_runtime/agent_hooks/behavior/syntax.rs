// SPDX-License-Identifier: Apache-2.0
//! A bounded reader for literal Rust selector expressions and their branch sites.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_TOKENS: usize = 32_768;
const MAX_DEPTH: usize = 64;
const MAX_BRANCHES: usize = 8;
const MAX_SELECTORS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::service_runtime::agent_hooks) enum Kind {
    Word,
    Literal,
    Punct,
    Opaque,
}

#[derive(Clone, Copy)]
pub(in crate::service_runtime::agent_hooks) struct Token<'a> {
    pub(in crate::service_runtime::agent_hooks) text: &'a str,
    pub(in crate::service_runtime::agent_hooks) kind: Kind,
    pub(in crate::service_runtime::agent_hooks) line: u32,
    pub(in crate::service_runtime::agent_hooks) parent: Option<usize>,
    pub(in crate::service_runtime::agent_hooks) close: usize,
    pub(in crate::service_runtime::agent_hooks) opaque: bool,
    /// The token's source text, quotes included, for readers that need a string's contents.
    pub(in crate::service_runtime::agent_hooks) raw: &'a str,
}

fn raw_prefix(bytes: &[u8]) -> Option<(usize, usize)> {
    let rest = bytes
        .strip_prefix(b"r")
        .or_else(|| bytes.strip_prefix(b"br"))
        .or_else(|| bytes.strip_prefix(b"cr"))?;
    let hashes = rest.iter().take_while(|&&byte| byte == b'#').count();
    (rest.get(hashes) == Some(&b'"')).then_some((bytes.len() - rest.len() + hashes + 1, hashes))
}

/// Shared with C6 (decision A25), which reads Rust through the same bounded token pass.
pub(in crate::service_runtime::agent_hooks) fn lex<'a>(
    source: &'a str,
    cancel: &AtomicBool,
) -> Option<Vec<Token<'a>>> {
    let bytes = source.as_bytes();
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut nesting: Vec<usize> = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < bytes.len() {
        if cancel.load(Ordering::Relaxed) || tokens.len() == MAX_TOKENS {
            return None;
        }
        let start = i;
        let at = line;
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
                match bytes.get(i..i + 2)? {
                    b"/*" => {
                        depth += 1;
                        if depth > MAX_DEPTH {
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
        let (kind, text) = if let Some((prefix, hashes)) = raw_prefix(rest) {
            i += prefix;
            loop {
                let byte = *bytes.get(i)?;
                line += u32::from(byte == b'\n');
                i += 1;
                if byte == b'"'
                    && bytes
                        .get(i..i + hashes)
                        .is_some_and(|suffix| suffix.iter().all(|&b| b == b'#'))
                {
                    i += hashes;
                    break;
                }
            }
            (Kind::Opaque, "")
        } else if rest[0] == b'"' || rest.starts_with(b"b\"") || rest.starts_with(b"c\"") {
            let plain = rest[0] == b'"';
            i += if plain { 1 } else { 2 };
            let begin = i;
            let mut unescaped = plain;
            while *bytes.get(i)? != b'"' {
                if bytes[i] == b'\\' {
                    unescaped = false;
                    i += 1;
                }
                if *bytes.get(i)? == b'\n' {
                    unescaped = false;
                    line += 1;
                }
                i += 1;
            }
            let text = &source[begin..i];
            i += 1;
            if unescaped {
                (Kind::Literal, text)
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
            (Kind::Word, &source[start..i])
        } else {
            i += if [b"::", b"=>", b"==", b"!=", b"&&", b"||", b"->"]
                .iter()
                .any(|pair| rest.starts_with(*pair))
            {
                2
            } else {
                1
            };
            (Kind::Punct, &source[start..i])
        };
        let parent = nesting.last().copied();
        let opaque = parent.is_some_and(|p| tokens[p].opaque || tokens[p].text != "{")
            || matches!(text, "{" | "(" | "[")
                && (tokens.last().is_some_and(|t| t.text == "!")
                    || tokens.len() >= 3
                        && tokens[tokens.len() - 2].text == "!"
                        && tokens[tokens.len() - 3].text.starts_with("macro_rules"));
        let pos = tokens.len();
        let close = if kind == Kind::Punct && matches!(text, ")" | "]" | "}") {
            let open = nesting.pop()?;
            if !matches!(
                (tokens[open].text, text),
                ("(", ")") | ("[", "]") | ("{", "}")
            ) {
                return None;
            }
            tokens[open].close = pos;
            open
        } else {
            if kind == Kind::Punct && matches!(text, "(" | "[" | "{") {
                if nesting.len() == MAX_DEPTH {
                    return None;
                }
                nesting.push(pos);
            }
            pos
        };
        tokens.push(Token {
            text,
            kind,
            line: at,
            parent,
            close,
            opaque,
            raw: &source[start..i],
        });
    }
    nesting.is_empty().then_some(tokens)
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

fn label(text: &str, limit: usize) -> bool {
    let lower = text.to_ascii_lowercase();
    text.len() <= limit
        && text.starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        && ![
            "password",
            "passwd",
            "secret",
            "credential",
            "token",
            "api_key",
            "apikey",
            "private_key",
            "access_key",
            "bearer",
            "ghp_",
            "gho_",
            "sk_live_",
            "sk_test_",
            "github_pat_",
            "xox",
            "akia",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
        && (text.bytes().filter(u8::is_ascii_digit).count() <= 4)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub name: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Branch {
    pub value: String,
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Selector {
    pub setting: String,
    pub setting_line: u32,
    pub default: Option<(String, u32)>,
    pub first: u32,
    pub last_header: u32,
    pub branches: Vec<Branch>,
    pub unknown_line: u32,
}

#[derive(Clone, Copy)]
struct Read<'a> {
    setting: &'a str,
    line: u32,
    default: Option<(&'a str, u32)>,
}

struct Rust<'a> {
    tokens: Vec<Token<'a>>,
}

impl<'a> Rust<'a> {
    fn is(&self, i: usize, text: &str) -> bool {
        self.tokens
            .get(i)
            .is_some_and(|token| token.kind != Kind::Literal && token.text == text)
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|tok| tok.kind == Kind::Word)
            .map(|tok| tok.text)
    }

    fn literal(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|tok| tok.kind == Kind::Literal)
            .map(|tok| tok.text)
    }

    fn next(&self, i: usize) -> usize {
        self.tokens[i].close.max(i) + 1
    }

    fn path(&self, mut i: usize) -> Option<usize> {
        self.word(i)?;
        i += 1;
        while self.is(i, "::") && self.word(i + 1).is_some() {
            i += 2;
        }
        Some(i)
    }

    fn read(&self, start: usize) -> Option<(Read<'a>, usize)> {
        let call = self.path(start)?;
        let name = self.word(call - 1)?;
        if !matches!(name, "var" | "env_or" | "config_or") || !self.is(call, "(") {
            return None;
        }
        let setting = self.literal(call + 1)?;
        if !label(setting, 64)
            || !setting.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
        {
            return None;
        }
        let mut end = self.next(call);
        let mut default = if name == "var" && end == call + 3 {
            None
        } else if name != "var" && end == call + 5 && self.is(call + 2, ",") {
            Some((self.literal(call + 3)?, self.tokens[call + 3].line))
        } else {
            return None;
        };
        if self.is(end, "?") && name == "var" {
            end += 1;
        }
        while self.is(end, ".") {
            let method = self.word(end + 1)?;
            let open = end + 2;
            if !self.is(open, "(") {
                return None;
            }
            let after = self.next(open);
            match method {
                "as_deref" | "as_str" | "ok" if after == open + 2 => (),
                "unwrap_or" if after == open + 3 && default.is_none() => {
                    default = Some((self.literal(open + 1)?, self.tokens[open + 1].line));
                }
                _ => return None,
            }
            end = after;
        }
        if default.is_some_and(|(value, _)| !value.is_empty() && !label(value, 24)) {
            return None;
        }
        Some((
            Read {
                setting,
                line: self.tokens[call + 1].line,
                default,
            },
            end,
        ))
    }

    fn operand(&self, control: usize, start: usize) -> Option<(Read<'a>, usize)> {
        if let Some(direct) = self.read(start) {
            return Some(direct);
        }
        let variable = self.word(start)?;
        let mut end = start + 1;
        if self.is(end, ".")
            && matches!(self.word(end + 1)?, "as_str" | "as_deref")
            && self.is(end + 2, "(")
            && self.is(end + 3, ")")
        {
            end += 4;
        }
        let parent = self.tokens[control].parent?;
        // Reject reuse, shadowing or assignment, including inside a nested expression.
        let last = self.tokens[parent + 1..control]
            .iter()
            .rposition(|tok| tok.kind == Kind::Word && tok.text == variable)?
            + parent
            + 1;
        if self.tokens[last].parent != Some(parent)
            || !self.is(last - 1, "let")
            || !self.is(last + 1, "=")
        {
            return None;
        }
        let (read, after) = self.read(last + 2)?;
        self.is(after, ";").then_some((read, end))
    }

    fn top(&self, mut i: usize, end: usize, needle: &str) -> Option<usize> {
        while i < end {
            if self.is(i, needle) {
                return Some(i);
            }
            i = self.next(i);
        }
        None
    }

    fn target(&self, mut start: usize, mut end: usize) -> Option<Target> {
        // A block's tail expression or a direct return. Skip complete nested expressions.
        if self.is(start, "{") && self.next(start) == end {
            start += 1;
            end -= 1;
            while let Some(semi) = self.top(start, end, ";") {
                if semi + 1 == end && self.is(start, "return") {
                    end = semi;
                    break;
                }
                start = semi + 1;
            }
        }
        if self.is(start, "return") {
            start += 1;
        }
        if self.is(start, "Ok") && self.is(start + 1, "(") && self.next(start + 1) == end {
            start += 2;
            end -= 1;
        }
        if start >= end {
            return None;
        }
        let mut path_end = self.path(start)?;
        while self.is(path_end, ".") && self.word(path_end + 1).is_some() {
            path_end += 2;
        }
        let name = self.word(path_end - 1)?;
        if !label(name, 64) || (path_end == start + 1 && path_end == end) {
            return None;
        }
        let complete = path_end == end
            || matches!(self.tokens.get(path_end)?.text, "(" | "{") && self.next(path_end) == end;
        complete.then(|| Target {
            name: name.to_owned(),
            line: self.tokens[path_end - 1].line,
        })
    }

    fn error(&self, mut start: usize, end: usize) -> Option<u32> {
        if self.is(start, "{") {
            start += 1;
        }
        if self.is(start, "return") {
            start += 1;
        }
        let name = self.word(start)?;
        let open = match name {
            "Err" if self.is(start + 1, "(") => start + 1,
            "bail" | "panic" | "unreachable"
                if self.is(start + 1, "!") && self.is(start + 2, "(") =>
            {
                start + 2
            }
            _ => return None,
        };
        let after = self.next(open);
        (after == end
            || self.tokens[after..end]
                .iter()
                .all(|t| matches!(t.text, ";" | "}")))
        .then_some(self.tokens[start].line)
    }

    fn arms(&self, brace: usize) -> Option<(Vec<Branch>, u32)> {
        let end = self.tokens[brace].close;
        let mut at = brace + 1;
        let mut branches = Vec::new();
        let mut known = BTreeSet::new();
        while at < end {
            let arrow = self.top(at, end, "=>")?;
            let body = arrow + 1;
            let after = if self.is(body, "{") {
                self.next(body)
            } else {
                self.top(body, end, ",").unwrap_or(end)
            };
            let next = after + usize::from(self.is(after, ","));
            if arrow == at + 1 && self.word(at).is_some() {
                if branches.is_empty() || next != end {
                    return None;
                }
                return Some((branches, self.error(body, after)?));
            }
            let target = self.target(body, after)?;
            let mut value_index = at;
            loop {
                let value = self.literal(value_index)?;
                if (!value.is_empty() && !label(value, 24))
                    || !known.insert(value)
                    || branches.len() == MAX_BRANCHES
                {
                    return None;
                }
                branches.push(Branch {
                    value: value.to_owned(),
                    target: target.clone(),
                });
                if value_index + 1 == arrow {
                    break;
                }
                if !self.is(value_index + 1, "|") || value_index + 2 >= arrow {
                    return None;
                }
                value_index += 2;
            }
            at = next;
        }
        None
    }

    fn if_arms(&self, variable: &str, mut comparator: usize) -> Option<(Vec<Branch>, u32)> {
        let mut branches = Vec::new();
        let mut known = BTreeSet::new();
        loop {
            if !self.is(comparator, "==") || !self.is(comparator + 2, "{") {
                return None;
            }
            let value = self.literal(comparator + 1)?;
            if (!value.is_empty() && !label(value, 24))
                || !known.insert(value)
                || branches.len() == MAX_BRANCHES
            {
                return None;
            }
            let open = comparator + 2;
            let after = self.next(open);
            branches.push(Branch {
                value: value.to_owned(),
                target: self.target(open, after)?,
            });
            if !self.is(after, "else") {
                return None;
            }
            if self.is(after + 1, "{") {
                return Some((branches, self.error(after + 1, self.next(after + 1))?));
            }
            if !self.is(after + 1, "if") || self.word(after + 2)? != variable {
                return None;
            }
            comparator = after + 3;
        }
    }

    fn selector(&self, i: usize) -> Option<Selector> {
        let (read, end) = self.operand(i, i + 1)?;
        let is_match = self.is(i, "match");
        let (branches, unknown_line) = if is_match && self.is(end, "{") {
            self.arms(end)?
        } else if !is_match && self.is(end, "==") {
            self.if_arms(self.word(i + 1)?, end)?
        } else {
            return None;
        };
        if read
            .default
            .is_some_and(|(value, _)| !branches.iter().any(|arm| arm.value == value))
        {
            return None;
        }
        Some(Selector {
            setting: read.setting.to_owned(),
            setting_line: read.line,
            default: read.default.map(|(value, line)| (value.to_owned(), line)),
            first: self.tokens[i].line,
            last_header: self.tokens[if is_match { end } else { end + 2 }].line,
            branches,
            unknown_line,
        })
    }
}

pub(super) fn selectors(text: &str, cancel: &AtomicBool) -> Option<Vec<Selector>> {
    let rust = Rust {
        tokens: lex(text, cancel)?,
    };
    let mut found = Vec::new();
    for (i, token) in rust.tokens.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if !token.opaque
            && token.kind == Kind::Word
            && matches!(token.text, "match" | "if")
            && let Some(selector) = rust.selector(i)
        {
            if found.len() == MAX_SELECTORS {
                return None;
            }
            found.push(selector);
        }
    }
    Some(found)
}

// The index nominates a definition, but the worktree must still contain its declaration.
pub(super) fn definition(text: &str, name: &str, line: u32, cancel: &AtomicBool) -> bool {
    lex(text, cancel).is_some_and(|tokens| {
        tokens.windows(2).any(|pair| {
            !pair[0].opaque
                && pair[0].kind == Kind::Word
                && pair[1].kind == Kind::Word
                && matches!(pair[0].text, "fn" | "struct" | "enum")
                && pair[1].text == name
                && (pair[0].line == line || pair[1].line == line)
        })
    })
}
