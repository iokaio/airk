// SPDX-License-Identifier: Apache-2.0
//! Closed spans and mandatory qualified calls. This layer does not infer runtime effects.

use super::super::behavior::syntax::{Kind, Token, lex};
use std::sync::atomic::AtomicBool;

const MAX_SOURCE: usize = 128 * 1024;
const MAX_FUNCTIONS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Csharp,
}

impl Language {
    pub(super) fn for_path(path: &str) -> Option<Self> {
        match path.rsplit_once('.')?.1 {
            "rs" => Some(Self::Rust),
            "cs" => Some(Self::Csharp),
            _ => None,
        }
    }
}

pub(super) struct Code<'a> {
    pub(super) lang: Language,
    tokens: Vec<Token<'a>>,
    functions: Vec<Function>,
}

struct Function {
    start: usize,
    name: usize,
    body: usize,
    owner: String,
}

pub(super) struct Change<'a> {
    pub(super) name: &'a str,
    pub(super) qualified: String,
    pub(super) spans: [(u32, u32); 2],
    pub(super) sites: [u32; 2],
    pub(super) kind: &'static str,
}

fn identifier(word: &str) -> bool {
    (1..=64).contains(&word.len())
        && word
            .bytes()
            .next()
            .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
        && word.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

fn rust_owner(path: &str) -> Option<String> {
    let (_, relative) = rust_source(path)?;
    let relative = relative.strip_suffix(".rs")?;
    let mut parts: Vec<_> = relative.split('/').collect();
    if matches!(parts.last(), Some(&("lib" | "main" | "mod"))) {
        parts.pop();
    }
    if !parts.iter().all(|name| identifier(name)) {
        return None;
    }
    let mut owner = String::from("crate::");
    for part in parts {
        owner.push_str(part);
        owner.push_str("::");
    }
    Some(owner)
}

pub(super) fn rust_source(path: &str) -> Option<(&str, &str)> {
    if let Some(relative) = path.strip_prefix("src/") {
        Some(("", relative))
    } else {
        path.rsplit_once("/src/")
    }
}

impl<'a> Code<'a> {
    pub(super) fn parse(path: &str, bytes: &'a [u8], cancel: &AtomicBool) -> Option<Self> {
        if bytes.len() > MAX_SOURCE {
            return None;
        }
        let lang = Language::for_path(path)?;
        let text = std::str::from_utf8(bytes)
            .ok()?
            .trim_start_matches('\u{feff}');
        let tokens = lex(text, cancel)?;
        // The shared token pass handles ordinary C# strings and punctuation.
        // Attributes, preprocessing and C# verbatim/interpolated/raw forms
        // require a language context this recognizer does not establish.
        if (lang == Language::Csharp && text.contains("\"\"\""))
            || tokens.iter().any(|t| {
                t.kind == Kind::Punct
                    && (t.text == "#" || lang == Language::Csharp && matches!(t.text, "@" | "$"))
            })
        {
            return None;
        }
        let mut source = Self {
            lang,
            tokens,
            functions: Vec::new(),
        };
        let rust = if lang == Language::Rust {
            Some(rust_owner(path)?)
        } else {
            None
        };
        for i in 0..source.tokens.len() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return None;
            }
            if !source.is(i, "pub") && !source.is(i, "public") {
                continue;
            }
            if let Some(function) = source.function(i, rust.as_deref()) {
                if source.functions.len() == MAX_FUNCTIONS {
                    return None;
                }
                source.functions.push(function);
            }
        }
        Some(source)
    }

    fn is(&self, i: usize, text: &str) -> bool {
        self.tokens
            .get(i)
            .is_some_and(|t| matches!(t.kind, Kind::Punct | Kind::Word) && t.text == text)
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|t| t.kind == Kind::Word && identifier(t.text))
            .map(|t| t.text)
    }

    fn next(&self, i: usize) -> usize {
        self.tokens[i].close.max(i) + 1
    }

    fn namespace(&self, class_open: usize) -> Option<String> {
        let class = class_open.checked_sub(2)?;
        if !self.is(class, "class") || !self.is(class_open.checked_sub(3)?, "static") {
            return None;
        }
        let name = self.word(class_open - 1)?;
        let parent = self.tokens[class_open].parent;
        for i in 0..class {
            if !self.is(i, "namespace") || self.tokens[i].parent.is_some() {
                continue;
            }
            let mut j = i + 1;
            let mut qualified = String::from("global::");
            while j < class {
                qualified.push_str(self.word(j)?);
                qualified.push('.');
                j += 1;
                if !self.is(j, ".") {
                    break;
                }
                j += 1;
            }
            if (parent == Some(j) && self.is(j, "{")) || (parent.is_none() && self.is(j, ";")) {
                qualified.push_str(name);
                qualified.push('.');
                return Some(qualified);
            }
        }
        None
    }

    fn function(&self, start: usize, rust: Option<&str>) -> Option<Function> {
        let first = self.tokens.get(start)?;
        if first.opaque {
            return None;
        }
        let (name, owner) = match self.lang {
            Language::Rust
                if self.is(start, "pub") && self.is(start + 1, "fn") && first.parent.is_none() =>
            {
                (start + 2, rust?.to_owned())
            }
            Language::Csharp
                if self.is(start, "public")
                    && self.is(start + 1, "static")
                    && self.word(start + 2).is_some() =>
            {
                (start + 3, self.namespace(first.parent?)?)
            }
            _ => return None,
        };
        self.word(name)?;
        if !self.is(name + 1, "(") {
            return None;
        }
        let mut body = self.next(name + 1);
        if self.lang == Language::Rust && self.is(body, "->") {
            self.word(body + 1)?;
            body += 2;
        }
        (self.is(body, "{") && self.tokens[body].parent == first.parent).then_some(Function {
            start,
            name,
            body,
            owner,
        })
    }

    fn span(&self, f: &Function) -> (u32, u32) {
        (
            self.tokens[f.start].line,
            self.tokens[self.tokens[f.body].close].line,
        )
    }

    fn body(&self, f: &Function) -> &[Token<'a>] {
        &self.tokens[f.body + 1..self.tokens[f.body].close]
    }

    fn unique(&self, owner: &str, name: &str) -> Option<&Function> {
        let mut matching = self
            .functions
            .iter()
            .filter(|f| f.owner == owner && self.word(f.name) == Some(name));
        let first = matching.next()?;
        // A same-type overload outside the recognized signature shape also
        // makes the qualified candidate ambiguous.
        let parent = self.tokens[first.name].parent;
        let ambiguous = self.tokens.iter().enumerate().any(|(i, t)| {
            i != first.name
                && t.parent == parent
                && self.word(i) == Some(name)
                && (self.is(i + 1, "(") || self.is(i + 1, "<"))
        });
        (matching.next().is_none() && !ambiguous).then_some(first)
    }

    fn first_condition(&self, f: &Function) -> Option<std::ops::Range<usize>> {
        let start = f.body + 1;
        if !self.is(start, "if") {
            return None;
        }
        let condition = start + 1;
        if self.is(condition, "(") {
            return Some(condition + 1..self.tokens[condition].close);
        }
        let end = (condition..self.tokens[f.body].close)
            .find(|&i| self.is(i, "{") && self.tokens[i].parent == Some(f.body))?;
        Some(condition..end)
    }

    fn returned_constant(&self, f: &Function) -> Option<usize> {
        let start = f.body + 1;
        let end = self.tokens[f.body].close;
        if self.is(start, "return") && start + 3 == end && self.is(start + 2, ";") {
            Some(start + 1)
        } else if self.lang == Language::Rust && start + 1 == end {
            Some(start)
        } else {
            None
        }
    }

    pub(super) fn change_from(
        &self,
        base: &Code<'_>,
        seen: &std::collections::BTreeSet<u32>,
    ) -> Option<Change<'a>> {
        let mut changes = self.functions.iter().filter_map(|head_fn| {
            let name = self.word(head_fn.name)?;
            let pair = self.unique(&head_fn.owner, name)?;
            let head_span = self.span(pair);
            seen.range(head_span.0..=head_span.1).next()?;
            let base_fn = base.unique(&head_fn.owner, name)?;
            if !same(
                &base.tokens[base_fn.start..base_fn.body],
                &self.tokens[head_fn.start..head_fn.body],
            ) {
                return None;
            }
            let (old, new) = (base.body(base_fn), self.body(head_fn));
            if old.len() != new.len() || old.iter().chain(new).any(|t| t.kind == Kind::Opaque) {
                return None;
            }
            let mut differences = old
                .iter()
                .zip(new)
                .enumerate()
                .filter(|(_, (a, b))| !equal(a, b));
            let (offset, (a, b)) = differences.next()?;
            if differences.next().is_some() {
                return None;
            }
            let integer_change = optional_integer(a)
                .zip(optional_integer(b))
                .is_some_and(|(l, r)| l != r);
            let condition_change = integer_change
                || a.kind == Kind::Punct
                    && b.kind == Kind::Punct
                    && ["<", ">", "==", "!="].contains(&a.text)
                    && ["<", ">", "==", "!="].contains(&b.text);
            let old_site = base_fn.body + 1 + offset;
            let new_site = head_fn.body + 1 + offset;
            let kind = if condition_change
                && self
                    .first_condition(head_fn)
                    .is_some_and(|span| span.contains(&new_site))
                && base
                    .first_condition(base_fn)
                    .is_some_and(|span| span.contains(&old_site))
            {
                "conditional"
            } else if integer_change
                && base.returned_constant(base_fn) == Some(old_site)
                && self.returned_constant(head_fn) == Some(new_site)
            {
                "constant"
            } else {
                return None;
            };
            Some(Change {
                name,
                qualified: format!("{}{name}", head_fn.owner),
                spans: [base.span(base_fn), head_span],
                sites: [a.line, b.line],
                kind,
            })
        });
        let first = changes.next()?;
        changes.next().is_none().then_some(first)
    }

    /// A qualified call that is the only expression in a public body.
    pub(super) fn calls(&self, change: &Change<'_>, line: u32) -> bool {
        self.functions.iter().any(|function| {
            let mut head = function.body + 1;
            let end = self.tokens[function.body].close;
            if self.is(head, "return") {
                head += 1;
            } else if self.lang == Language::Csharp {
                return false;
            }
            let Some(open) = (head..end).find(|&i| self.is(i, "(")) else {
                return false;
            };
            if open == head || self.tokens[open - 1].line != line {
                return false;
            }
            // Only identifier/punctuation tokens can spell a qualified callee.
            let callee = &self.tokens[head..open];
            if callee
                .iter()
                .any(|t| !matches!(t.kind, Kind::Word | Kind::Punct))
                || callee.iter().map(|t| t.text).collect::<String>() != change.qualified
            {
                return false;
            }
            let close = self.tokens[open].close;
            let args = &self.tokens[open + 1..close];
            let simple_args = args.is_empty()
                || args.len() % 2 == 1
                    && args.iter().enumerate().all(|(i, t)| {
                        if i % 2 == 0 {
                            t.kind == Kind::Word
                                && (identifier(t.text) || optional_integer(t).is_some())
                        } else {
                            t.kind == Kind::Punct && t.text == ","
                        }
                    });
            simple_args
                && (close + 1 == end && self.lang == Language::Rust
                    || close + 2 == end && self.is(close + 1, ";"))
        })
    }
}

fn optional_integer(token: &Token<'_>) -> Option<u64> {
    (token.kind == Kind::Word).then_some(())?;
    token.text.replace('_', "").parse().ok()
}

fn equal(a: &Token<'_>, b: &Token<'_>) -> bool {
    a.kind == b.kind && a.text == b.text
}

fn same(a: &[Token<'_>], b: &[Token<'_>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(l, r)| equal(l, r))
}
