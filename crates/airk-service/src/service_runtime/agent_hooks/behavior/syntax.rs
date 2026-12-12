// SPDX-License-Identifier: Apache-2.0
//! A bounded reader for literal Rust selector expressions and their branch sites.

mod liveness;

pub(in crate::service_runtime::agent_hooks) use liveness::name_shadowed;

use super::super::{budget::ScanBudget, text::CodeProjection};
use std::collections::BTreeSet;
use std::ops::Range;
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
    /// Set by `lex_live` when text the live reader removed separates this token from the one
    /// before it, so a reader never joins operands across a hidden gap.
    pub(in crate::service_runtime::agent_hooks) gapped: bool,
    /// The raw lexer retains an opaque position for excluded conditional tokens.
    pub(in crate::service_runtime::agent_hooks) conditional: bool,
}

fn raw_prefix(bytes: &[u8]) -> Option<(usize, usize)> {
    let rest = bytes
        .strip_prefix(b"r")
        .or_else(|| bytes.strip_prefix(b"br"))
        .or_else(|| bytes.strip_prefix(b"cr"))?;
    let hashes = rest
        .iter()
        .take(256)
        .take_while(|&&byte| byte == b'#')
        .count();
    (hashes <= 255 && rest.get(hashes) == Some(&b'"'))
        .then_some((bytes.len() - rest.len() + hashes + 1, hashes))
}

/// Shared with C6 (decision A25), which reads Rust through the same bounded token pass.
pub(in crate::service_runtime::agent_hooks) fn lex<'a>(
    source: &'a str,
    cancel: &AtomicBool,
) -> Option<Vec<Token<'a>>> {
    lex_checked(source, cancel, None)
}

/// Tokenize original live code spans and explicit Rust operands in source order.
pub(in crate::service_runtime::agent_hooks) fn lex_live<'a>(
    source: &'a str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Token<'a>>> {
    use super::super::text::{OperandKind, TextFormat, structural_spans};

    let layout = structural_spans(source.as_bytes(), TextFormat::Rust, scan).ok()?;
    let mut code = layout.live.into_iter().peekable();
    let mut operands = layout.operands.into_iter().peekable();
    let mut tokens = Vec::new();
    let mut nesting = Vec::new();
    let offset = |part: &str| part.as_ptr() as usize - source.as_ptr() as usize;
    // Where the previous live piece ended, and whether the next token follows a hidden gap.
    let mut previous_end = 0;
    let mut hidden = false;
    loop {
        scan.checkpoint().ok()?;
        let start = match (operands.peek(), code.peek()) {
            (Some(operand), Some(span)) => offset(operand.text).min(offset(span.text)),
            (Some(operand), None) => offset(operand.text),
            (None, Some(span)) => offset(span.text),
            (None, None) => break,
        };
        hidden = hidden
            || !tokens.is_empty()
                && source
                    .as_bytes()
                    .get(previous_end..start)
                    .is_none_or(|gap| !gap.iter().all(u8::is_ascii_whitespace));
        let before = tokens.len();
        if let Some(operand) = operands.peek()
            && code
                .peek()
                .is_none_or(|span| operand.text.as_ptr() < span.text.as_ptr())
        {
            let operand = operands.next()?;
            scan.charge_matches(1).ok()?;
            let literal = if operand.kind == OperandKind::RustString {
                plain_string(operand.text, scan)?
            } else {
                None
            };
            let (kind, text) = literal.map_or((Kind::Opaque, ""), |value| (Kind::Literal, value));
            push_token(
                &mut tokens,
                &mut nesting,
                kind,
                text,
                u32::try_from(operand.line).ok()?,
                operand.text,
            )?;
            previous_end = offset(operand.text) + operand.text.len();
        } else if let Some(span) = code.next() {
            previous_end = offset(span.text) + span.text.len();
            scan.charge_matches(1).ok()?;
            let line = u32::try_from(span.line).ok()?;
            let mut remaining = span.text;
            while !remaining.is_empty() {
                scan.charge_matches(1).ok()?;
                let first = remaining.chars().next()?;
                if first.is_ascii_whitespace() {
                    remaining = &remaining[first.len_utf8()..];
                    continue;
                }
                let (kind, width, prefix) = if word_char(first) {
                    let (width, prefix) = word_width(remaining, scan.token().flag(), Some(scan))?;
                    (Kind::Word, width, prefix)
                } else {
                    (Kind::Punct, punctuation_width(remaining.as_bytes()), 0)
                };
                let (raw, rest) = remaining.split_at_checked(width)?;
                push_token(&mut tokens, &mut nesting, kind, &raw[prefix..], line, raw)?;
                remaining = rest;
            }
        } else {
            break;
        }
        if tokens.len() > before {
            tokens[before].gapped = hidden;
            hidden = false;
        }
    }
    nesting.is_empty().then_some(tokens)
}

/// An ordinary unescaped, single-line Rust string. The outer reader has
/// already isolated its full literal spelling.
fn plain_string<'a>(raw: &'a str, scan: &ScanBudget<'_>) -> Option<Option<&'a str>> {
    let Some(body) = raw
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    else {
        return Some(None);
    };
    for byte in scan.iter(body.bytes()) {
        if matches!(byte.ok()?, b'\\' | b'\n') {
            return Some(None);
        }
    }
    Some(Some(body))
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || !ch.is_ascii()
}

fn tick(cancel: &AtomicBool, scan: Option<&ScanBudget<'_>>) -> Option<()> {
    if let Some(scan) = scan {
        scan.charge_matches(1).ok()?;
    }
    (!cancel.load(Ordering::Relaxed)).then_some(())
}

fn word_width(
    source: &str,
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
) -> Option<(usize, usize)> {
    let prefix =
        usize::from(source.strip_prefix("r#").is_some_and(|rest| {
            rest.starts_with(|ch: char| word_char(ch) && !ch.is_ascii_digit())
        })) * 2;
    let mut width = prefix;
    for ch in source.get(prefix..)?.chars() {
        tick(cancel, scan)?;
        if !word_char(ch) {
            break;
        }
        width += ch.len_utf8();
    }
    Some((width, prefix))
}

/// Source byte ranges to mask for the structural Rust reader. With no possible
/// cfg spelling there is no need to tokenize the source to prove an empty mask.
pub(in crate::service_runtime::agent_hooks) fn rust_conditional_ranges(
    source: &str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Range<usize>>> {
    let mut possible = false;
    let bytes = source.as_bytes();
    // The structural reader charges these same source bytes as it consumes them.
    for start in (0..bytes.len()).step_by(1024) {
        scan.checkpoint().ok()?;
        let end = (start + 1026).min(bytes.len());
        if bytes[start..end].windows(3).any(|window| window == b"cfg") {
            possible = true;
            break;
        }
    }
    if !possible {
        return Some(Vec::new());
    }
    let cancel = scan.token().flag();
    let tokens = lex_source(source, cancel, Some(scan))?;
    let start = source.as_ptr().addr();
    let mut result = Vec::new();
    for item in scan.iter(liveness::ranges(&tokens, cancel, Some(scan))?) {
        let range = item.ok()?;
        let first = tokens[range.start].raw.as_ptr().addr().checked_sub(start)?;
        let last = tokens[range.end - 1].raw;
        let end = last
            .as_ptr()
            .addr()
            .checked_sub(start)?
            .checked_add(last.len())?;
        result.push(first..end);
    }
    Some(result)
}

fn punctuation_width(bytes: &[u8]) -> usize {
    if [b"::", b"=>", b"==", b"!=", b"&&", b"||", b"->"]
        .iter()
        .any(|pair| bytes.starts_with(*pair))
    {
        2
    } else {
        1
    }
}

pub(in crate::service_runtime::agent_hooks) fn lex_with_budget<'a>(
    source: &'a str,
    budget: &ScanBudget<'_>,
) -> Option<Vec<Token<'a>>> {
    lex_checked(source, budget.token().flag(), Some(budget))
}

pub(in crate::service_runtime::agent_hooks) fn lex_projected<'a>(
    source: &'a CodeProjection,
    budget: &ScanBudget<'_>,
) -> Option<Vec<Token<'a>>> {
    let tokens = lex_with_budget(source.as_str(), budget)?;
    for item in budget.iter(&tokens) {
        let token = item.ok()?;
        if !token.conditional
            && matches!(token.kind, Kind::Word | Kind::Punct)
            && !source.is_structural(token.raw)
        {
            return None;
        }
    }
    Some(tokens)
}

pub(in crate::service_runtime::agent_hooks) fn lex_budgeted<'a>(
    source: &'a str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Token<'a>>> {
    scan.charge_bytes(source.len()).ok()?;
    lex_checked(source, scan.token().flag(), Some(scan))
}

/// Keep unevaluated Rust conditions for declaration proofs. Callers must account for every
/// governing condition before citing a declaration, and cannot use these tokens as live code.
pub(in crate::service_runtime::agent_hooks) fn lex_rust_declarations<'a>(
    source: &'a str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Token<'a>>> {
    scan.charge_bytes(source.len()).ok()?;
    lex_source(source, scan.token().flag(), Some(scan))
}

/// Apply the shared Rust liveness rules to retained declaration tokens.
/// The caller may exempt a proved outer attribute at its opening bracket.
pub(in crate::service_runtime::agent_hooks) fn declaration_conditional_ranges(
    tokens: &[Token<'_>],
    scan: &ScanBudget<'_>,
    allowed_outer_attribute: impl FnMut(usize) -> bool,
) -> Option<Vec<Range<usize>>> {
    liveness::ranges_with(
        tokens,
        scan.token().flag(),
        Some(scan),
        allowed_outer_attribute,
    )
}

fn lex_checked<'a>(
    source: &'a str,
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
) -> Option<Vec<Token<'a>>> {
    let mut tokens = lex_source(source, cancel, scan)?;
    for range in liveness::ranges(&tokens, cancel, scan)? {
        for token in &mut tokens[range] {
            tick(cancel, scan)?;
            token.conditional = true;
            token.kind = Kind::Opaque;
            token.text = "";
            token.opaque = true;
            token.gapped = true;
        }
    }
    Some(tokens)
}

fn lex_source<'a>(
    source: &'a str,
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
) -> Option<Vec<Token<'a>>> {
    let bytes = source.as_bytes();
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut nesting: Vec<usize> = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < bytes.len() {
        if let Some(scan) = scan {
            scan.charge_matches(1).ok()?;
        }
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
                if let Some(scan) = scan {
                    scan.charge_matches(1).ok()?;
                }
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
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
                if let Some(scan) = scan {
                    scan.charge_matches(1).ok()?;
                }
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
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
                if let Some(scan) = scan {
                    scan.charge_matches(1).ok()?;
                }
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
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
            let (width, prefix) = word_width(source.get(i..)?, cancel, scan)?;
            i += width;
            (Kind::Word, source.get(start + prefix..i)?)
        } else {
            i += punctuation_width(rest);
            (Kind::Punct, &source[start..i])
        };
        push_token(&mut tokens, &mut nesting, kind, text, at, &source[start..i])?;
    }
    nesting.is_empty().then_some(tokens)
}

fn push_token<'a>(
    tokens: &mut Vec<Token<'a>>,
    nesting: &mut Vec<usize>,
    kind: Kind,
    text: &'a str,
    at: u32,
    raw: &'a str,
) -> Option<()> {
    if tokens.len() == MAX_TOKENS {
        return None;
    }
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
        raw,
        gapped: false,
        conditional: false,
    });
    Some(())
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
    pub lookup: bool,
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

struct Rust<'a, 'b, 't> {
    source: &'a str,
    tokens: Vec<Token<'a>>,
    scan: &'b ScanBudget<'t>,
    std_shadowed: bool,
    err_shadowed: bool,
}

impl<'a> Rust<'a, '_, '_> {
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
            self.scan.charge_matches(1).ok()?;
            i += 2;
        }
        Some(i)
    }

    fn matches(&self, at: usize, expected: &[&str]) -> bool {
        expected
            .iter()
            .enumerate()
            .all(|(offset, word)| self.is(at + offset, word))
    }

    fn header_start(&self, at: usize) -> Option<usize> {
        let mut i = at;
        while let Some(prev) = i.checked_sub(1) {
            self.scan.charge_matches(1).ok()?;
            if self.tokens[prev].kind == Kind::Punct
                && matches!(self.tokens[prev].text, "{" | "}" | ";")
            {
                break;
            }
            i = if self.is(prev, "]") || self.is(prev, ")") {
                self.tokens[prev].close
            } else {
                prev
            };
        }
        Some(i)
    }

    fn guarded_header(&self, start: usize, end: usize) -> Option<bool> {
        for item in self.scan.iter(start..end) {
            let at = item.ok()?;
            if self.matches(at, &["#", "["]) {
                let head = at + 2;
                if matches!(self.word(head), Some("cfg" | "cfg_attr" | "test"))
                    || self.matches(head, &["tokio", "::", "test"])
                {
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    fn active(&self, mut at: usize) -> Option<()> {
        if self.tokens.get(at)?.opaque {
            return None;
        }
        loop {
            if self.guarded_header(self.header_start(at)?, at)? {
                return None;
            }
            match self.tokens[at].parent {
                Some(parent) => at = parent,
                None => return Some(()),
            }
        }
    }

    fn direct_var(&self, at: usize) -> Option<usize> {
        if self.std_shadowed {
            return None;
        }
        if self.matches(at, &["::", "std", "::", "env", "::", "var", "("]) {
            return Some(at + 6);
        }
        self.matches(at, &["std", "::", "env", "::", "var", "("])
            .then_some(at + 5)
    }

    /// An injected lookup counts only with a witnessed direct, parameter-
    /// preserving standard-environment wrapper in this file.
    fn injected_var(&self, control: usize, at: usize) -> Option<usize> {
        let lookup = self.word(at)?;
        if !self.is(at + 1, "(") {
            return None;
        }
        let body = self.tokens[control].parent?;
        if self.tokens[body].parent.is_some() {
            return None;
        }
        let mut function = None;
        for item in self.scan.iter(self.header_start(body)?..body) {
            let i = item.ok()?;
            if self.tokens[i].parent.is_none() && self.is(i, "fn") {
                function = Some(i);
                break;
            }
        }
        let function = function?;
        let worker = self.word(function + 1)?;
        let params = [
            "(", lookup, ":", "impl", "Fn", "(", "&", "str", ")", "->", "Option", "<", "String",
            ">",
        ];
        let tail = function + 2 + params.len();
        if !self.matches(function + 2, &params)
            || !self.is(tail + usize::from(self.is(tail, ",")), ")")
        {
            return None;
        }
        // Before the selected expression there can be calls through the lookup,
        // but no redefinition, pattern binding or other use of its name.
        for item in self.scan.iter(body + 1..at) {
            let i = item.ok()?;
            if self.is(i, lookup) && !self.is(i + 1, "(") {
                return None;
            }
        }
        let mut wrappers = 0;
        for item in self.scan.iter(self.tokens.iter().enumerate()) {
            let (i, token) = item.ok()?;
            if token.parent.is_some() || !self.is(i, "fn") || !self.matches(i + 2, &["(", ")"]) {
                continue;
            }
            let open = self.top(i + 4, self.tokens.len(), "{")?;
            if !self.matches(open, &["{", worker, "(", "|"]) || self.active(i).is_none() {
                continue;
            }
            let key = self.word(open + 4)?;
            let var = if self.is(open + 5, "|") {
                self.direct_var(open + 6)
            } else {
                None
            };
            if let Some(call) = var
                && self.matches(call, &["(", key, ")", ".", "ok", "(", ")", ")", "}"])
                && self.tokens[open].close == call + 8
            {
                wrappers += 1;
                if wrappers > 1 {
                    return None;
                }
            }
        }
        (wrappers == 1).then_some(at + 1)
    }

    fn read(&self, control: usize, start: usize) -> Option<(Read<'a>, usize)> {
        let call = self.direct_var(start).or_else(|| {
            self.literal(start + 2)?;
            self.injected_var(control, start)
        })?;
        let setting = self.literal(call + 1)?;
        if !label(setting, 64)
            || !setting.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
            || self.next(call) != call + 3
        {
            return None;
        }
        let mut end = self.next(call);
        let mut default = None;
        if self.is(end, "?") {
            end += 1;
        }
        while self.is(end, ".") {
            self.scan.charge_matches(1).ok()?;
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
        if let Some(direct) = self.read(control, start) {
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
        let mut binding = None;
        for item in self.scan.iter((parent + 1..control).rev()) {
            let i = item.ok()?;
            if self.word(i) == Some(variable) {
                binding = Some(i);
                break;
            }
        }
        let last = binding?;
        if self.tokens[last].parent != Some(parent)
            || !self.is(last - 1, "let")
            || !self.is(last + 1, "=")
        {
            return None;
        }
        self.active(last)?;
        let (read, after) = self.read(control, last + 2)?;
        self.is(after, ";").then_some((read, end))
    }

    fn top(&self, mut i: usize, end: usize, needle: &str) -> Option<usize> {
        while i < end {
            self.scan.charge_matches(1).ok()?;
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
            self.scan.charge_matches(1).ok()?;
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
            lookup: path_end == start + 1 && self.is(path_end, "("),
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
            "Err" if !self.err_shadowed && self.is(start + 1, "(") => start + 1,
            "bail" | "panic" | "unreachable"
                if self.is(start + 1, "!")
                    && self.is(start + 2, "(")
                    && !name_shadowed(self.source, name, self.scan)? =>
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
            self.scan.charge_matches(1).ok()?;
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
            self.scan.charge_matches(1).ok()?;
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
        self.active(i)?;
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

fn parsed<'a, 'b, 't>(text: &'a str, scan: &'b ScanBudget<'t>) -> Option<Rust<'a, 'b, 't>> {
    let tokens = lex_live(text, scan)?;
    Some(Rust {
        source: text,
        tokens,
        scan,
        std_shadowed: name_shadowed(text, "std", scan)?,
        err_shadowed: name_shadowed(text, "Err", scan)?,
    })
}

pub(super) fn selectors(text: &str, scan: &ScanBudget<'_>) -> Option<Vec<Selector>> {
    let rust = parsed(text, scan)?;
    let mut found = Vec::new();
    for item in scan.iter(rust.tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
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
    scan.charge_matches(0).ok()?;
    Some(found)
}

// Only an active function declaration at the nominated line can be cited.
pub(super) fn definition(text: &str, name: &str, line: u32, scan: &ScanBudget<'_>) -> Option<bool> {
    let Some(rust) = parsed(text, scan) else {
        scan.charge_matches(0).ok()?;
        return Some(false);
    };
    let mut matches = 0;
    let mut cited = false;
    for item in scan.iter(rust.tokens.windows(2).enumerate()) {
        let (i, pair) = item.ok()?;
        if rust.is(i, "fn") && rust.word(i + 1) == Some(name) && rust.active(i).is_some() {
            matches += 1;
            cited |= pair[0].line == line || pair[1].line == line;
        }
    }
    Some(matches == 1 && cited)
}
