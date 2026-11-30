// SPDX-License-Identifier: Apache-2.0
//! Closed Rust spans and direct qualified calls. This layer does not infer runtime effects.

use super::super::{
    behavior::syntax::{Kind, Token, lex},
    budget::ScanBudget,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_FUNCTIONS: usize = 64;

pub(super) struct Code<'a> {
    module: &'a str,
    tokens: Vec<Token<'a>>,
    functions: BTreeMap<&'a str, Function>,
}

struct Function {
    start: usize,
    body: usize,
}

pub(super) struct Change<'a> {
    pub(super) name: &'a str,
    module: &'a str,
    pub(super) spans: [(u32, u32); 2],
    pub(super) sites: [u32; 2],
    pub(super) kind: &'static str,
}

pub(super) fn identifier(word: &str) -> bool {
    (1..=64).contains(&word.len())
        && word.starts_with(|ch: char| ch == '_' || ch.is_ascii_alphabetic())
        && word.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

impl<'a> Code<'a> {
    pub(super) fn parse(module: &'a str, text: &'a str, scan: &ScanBudget<'_>) -> Option<Self> {
        let tokens = lex(text.trim_start_matches('\u{feff}'), scan.token().flag())?;
        for token in scan.iter(&tokens) {
            let token = token.ok()?;
            if token.kind == Kind::Punct && token.text == "#" {
                return None;
            }
        }
        let mut code = Self {
            module,
            tokens,
            functions: BTreeMap::new(),
        };
        let mut start = 0;
        // Require only ordinary top-level functions. Imports, re-exports, and
        // macros cannot supply competing definitions within this grammar.
        while start < code.tokens.len() {
            scan.charge_matches(1).ok()?;
            let (name, function) = code.function(start)?;
            start = code.tokens[function.body].close + 1;
            if code.functions.len() == MAX_FUNCTIONS
                || code.functions.insert(name, function).is_some()
            {
                return None;
            }
        }
        Some(code)
    }

    fn is(&self, i: usize, text: &str) -> bool {
        self.tokens.get(i).is_some_and(|token| {
            matches!(token.kind, Kind::Punct | Kind::Word) && token.text == text
        })
    }

    fn word(&self, i: usize) -> Option<&'a str> {
        self.tokens
            .get(i)
            .filter(|token| token.kind == Kind::Word && identifier(token.text))
            .map(|token| token.text)
    }

    fn function(&self, start: usize) -> Option<(&'a str, Function)> {
        let declaration = start + usize::from(self.is(start, "pub"));
        if !self.is(declaration, "fn") || !self.is(declaration + 2, "(") {
            return None;
        }
        let name = self.word(declaration + 1)?;
        let mut body = self.tokens[declaration + 2].close + 1;
        if self.is(body, "->") {
            self.word(body + 1)?;
            body += 2;
        }
        self.is(body, "{")
            .then_some((name, Function { start, body }))
    }

    fn span(&self, function: &Function) -> (u32, u32) {
        (
            self.tokens[function.start].line,
            self.tokens[self.tokens[function.body].close].line,
        )
    }

    fn body(&self, function: &Function) -> &[Token<'a>] {
        &self.tokens[function.body + 1..self.tokens[function.body].close]
    }

    fn condition(&self, function: &Function) -> Option<std::ops::Range<usize>> {
        let first = function.body + 1;
        // A closed simple guard has no bindings, calls, macros or nested expressions.
        let test = first + 1;
        let operator = self.tokens.get(test + 1)?.text;
        (self.is(first, "if")
            && self.word(test).is_some()
            && matches!(operator, "<" | ">" | "==" | "!=")
            && integer(self.tokens.get(test + 2)?).is_some()
            && self.is(test + 3, "{"))
        .then_some(test + 1..test + 3)
    }

    fn returned_constant(&self, function: &Function) -> Option<usize> {
        let first = function.body + 1;
        let end = self.tokens[function.body].close;
        if self.is(first, "return") && first + 3 == end && self.is(first + 2, ";") {
            Some(first + 1)
        } else {
            (first + 1 == end).then_some(first)
        }
    }

    pub(super) fn change_from(
        &self,
        base: &Code<'_>,
        seen: &BTreeSet<u32>,
        scan: &ScanBudget<'_>,
    ) -> Option<Change<'a>> {
        let mut change = None;
        for pair in scan.iter(&self.functions) {
            let (&name, head_fn) = pair.ok()?;
            let head_span = self.span(head_fn);
            if !self.is(head_fn.start, "pub")
                || seen.range(head_span.0..=head_span.1).next().is_none()
            {
                continue;
            }
            let Some(base_fn) = base.functions.get(name) else {
                continue;
            };
            let signatures = (
                &base.tokens[base_fn.start..base_fn.body],
                &self.tokens[head_fn.start..head_fn.body],
            );
            if signatures.0.len() != signatures.1.len() {
                continue;
            }
            let mut signature_equal = true;
            for pair in scan.iter(signatures.0.iter().zip(signatures.1)) {
                let (a, b) = pair.ok()?;
                if a.kind != b.kind || a.text != b.text {
                    signature_equal = false;
                    break;
                }
            }
            if !signature_equal {
                continue;
            }

            let (old, new) = (base.body(base_fn), self.body(head_fn));
            if old.len() != new.len() {
                continue;
            }
            let mut different = None;
            let mut simple = true;
            for pair in scan.iter(old.iter().zip(new).enumerate()) {
                let (offset, (a, b)) = pair.ok()?;
                if a.kind == Kind::Opaque || b.kind == Kind::Opaque {
                    simple = false;
                    break;
                }
                if (a.kind != b.kind || a.text != b.text) && different.replace(offset).is_some() {
                    simple = false;
                    break;
                }
            }
            let Some(offset) = different.filter(|_| simple) else {
                continue;
            };
            let (a, b) = (&old[offset], &new[offset]);
            let integer_change = integer(a).zip(integer(b)).is_some_and(|(l, r)| l != r);
            let different_comparator = a.kind == Kind::Punct && b.kind == Kind::Punct;
            let old_site = base_fn.body + 1 + offset;
            let new_site = head_fn.body + 1 + offset;
            let kind = if (integer_change || different_comparator)
                && base
                    .condition(base_fn)
                    .is_some_and(|span| span.contains(&old_site))
                && self
                    .condition(head_fn)
                    .is_some_and(|span| span.contains(&new_site))
            {
                "conditional"
            } else if integer_change
                && base.returned_constant(base_fn) == Some(old_site)
                && self.returned_constant(head_fn) == Some(new_site)
            {
                "constant"
            } else {
                continue;
            };
            if change.is_some() {
                return None;
            }
            change = Some(Change {
                name,
                module: self.module,
                spans: [base.span(base_fn), head_span],
                sites: [a.line, b.line],
                kind,
            });
        }
        change
    }

    /// The qualified call must be the only expression in a public body.
    pub(super) fn calls(
        &self,
        change: &Change<'_>,
        line: u32,
        scan: &ScanBudget<'_>,
    ) -> Option<bool> {
        for function in scan.iter(self.functions.values()) {
            let function = function.ok()?;
            if !self.is(function.start, "pub") {
                continue;
            }
            let first = function.body + 1;
            let returns = self.is(first, "return");
            let start = first + usize::from(returns);
            let callee = ["crate", "::", change.module, "::", change.name, "("];
            if !callee
                .iter()
                .enumerate()
                .all(|(i, part)| self.is(start + i, part))
                || self.tokens[start + 4].line != line
            {
                continue;
            }
            let open = start + 5;
            let close = self.tokens[open].close;
            let end = self.tokens[function.body].close;
            if (returns && (close + 2 != end || !self.is(close + 1, ";")))
                || (!returns && close + 1 != end)
            {
                continue;
            }
            let args = &self.tokens[open + 1..close];
            if args.is_empty() {
                return Some(true);
            }
            if args.len().is_multiple_of(2) {
                continue;
            }
            let mut simple = true;
            for argument in scan.iter(args.iter().enumerate()) {
                let (i, token) = argument.ok()?;
                if if i.is_multiple_of(2) {
                    token.kind != Kind::Word
                        || !(identifier(token.text) || integer(token).is_some())
                } else {
                    token.kind != Kind::Punct || token.text != ","
                } {
                    simple = false;
                    break;
                }
            }
            if simple {
                return Some(true);
            }
        }
        Some(false)
    }
}

fn integer(token: &Token<'_>) -> Option<u64> {
    if token.kind != Kind::Word
        || !token.text.starts_with(|ch: char| ch.is_ascii_digit())
        || token.text.len() > 24
    {
        return None;
    }
    token.text.replace('_', "").parse().ok()
}
