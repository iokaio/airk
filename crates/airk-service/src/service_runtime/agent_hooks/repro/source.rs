// SPDX-License-Identifier: Apache-2.0
//! Syntactic xUnit and libtest entry points and their local setup sites.

use super::ScanBudget;
use super::super::{projection, text::{OperandKind, TextFormat, structural_spans}};
use crate::service_runtime::agent_hooks::behavior::syntax::{Kind, Token, lex_budgeted};
use airk_core::agent_assist::secret_marker;
use std::collections::BTreeSet;

const MAX_TESTS: usize = 48;
const MAX_INPUTS: usize = 10;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) label: String,
    pub(super) line: u32,
}

#[derive(Debug)]
pub(super) struct Test {
    pub(super) name: String,
    pub(super) line: u32,
    pub(super) inputs: Vec<Site>,
    pub(super) assertions: Vec<u32>,
    pub(super) guards: Vec<Site>,
}

pub(super) fn safe_token(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        && !secret_marker(text)
        && !(text.len() >= 24
            && text.bytes().all(|b| b.is_ascii_alphanumeric())
            && text.bytes().any(|b| b.is_ascii_digit()))
}

fn is(token: &Token<'_>, text: &str) -> bool {
    matches!(token.kind, Kind::Word | Kind::Punct) && token.text == text
}

fn word<'a>(token: &Token<'a>) -> Option<&'a str> {
    (token.kind == Kind::Word && safe_token(token.text, 64)).then_some(token.text)
}

fn pattern(tokens: &[Token<'_>], words: &[&str]) -> bool {
    tokens.len() == words.len() && tokens.iter().zip(words).all(|(t, s)| is(t, s))
}

pub(super) fn issue_number(selector: &str) -> Option<&str> {
    let digits = selector.strip_prefix("Issue")?;
    (!digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(digits)
}

fn name_matches(name: &str, qualified: &str, selector: &str) -> bool {
    name.eq_ignore_ascii_case(selector)
        || qualified.eq_ignore_ascii_case(selector)
        || issue_number(selector).is_some()
            && name
                .get(..selector.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(selector))
            && name
                .as_bytes()
                .get(selector.len())
                .is_some_and(|b| *b == b'_' || b.is_ascii_uppercase())
}

fn attributes<'a, 'text>(
    tokens: &'a [Token<'text>],
    mut start: usize,
    rust: bool,
) -> impl Iterator<Item = &'a [Token<'text>]> {
    std::iter::from_fn(move || {
        let end = start.checked_sub(1)?;
        let close = tokens.get(end)?;
        if !is(close, "]") {
            return None;
        }
        let open = close.close;
        let next = if rust {
            let hash = open.checked_sub(1)?;
            is(tokens.get(hash)?, "#").then_some(hash)?
        } else {
            open
        };
        start = next;
        tokens.get(open + 1..end)
    })
}

fn close_index(tokens: &[Token<'_>], open: usize) -> Option<usize> {
    let at = tokens.get(open)?.close;
    (at > open && at < tokens.len()).then_some(at)
}

fn literal<'a>(token: &Token<'a>) -> Option<&'a str> {
    (token.kind == Kind::Literal).then_some(token.text)
}

fn trait_matches(attr: &[Token<'_>], selector: &str) -> bool {
    let Some(digits) = issue_number(selector) else {
        return false;
    };
    let [name, open, key, comma, value, close] = attr else {
        return false;
    };
    is(name, "Trait")
        && is(open, "(")
        && literal(key) == Some("Issue")
        && is(comma, ",")
        && literal(value) == Some(digits)
        && is(close, ")")
}

fn rust_guard(attr: &[Token<'_>]) -> Option<Site> {
    if !attr.first().is_some_and(|t| is(t, "cfg")) {
        return None;
    }
    let line = attr[0].line;
    let label = match attr {
        [_, open, name, close]
            if is(open, "(")
                && is(close, ")")
                && matches!(word(name)?, "windows" | "unix" | "test") =>
        {
            word(name)?.to_owned()
        }
        [_, open, key, eq, value, close]
            if is(open, "(")
                && is(eq, "=")
                && is(close, ")")
                && matches!(
                    word(key)?,
                    "target_os" | "target_arch" | "target_env" | "feature"
                ) =>
        {
            let concrete = literal(value)?;
            if !safe_token(concrete, 32) {
                return None;
            }
            format!("{}={concrete}", key.text)
        }
        _ => return None,
    };
    Some(Site { label, line })
}

fn rust_scope(
    tokens: &[Token<'_>],
    start: usize,
    scan: &ScanBudget<'_>,
) -> Option<(String, Vec<Site>)> {
    let mut modules = Vec::new();
    let mut guards = Vec::new();
    let mut parent = tokens.get(start)?.parent;
    while let Some(index) = parent {
        scan.charge_matches(1).ok()?;
        if modules.len() == 4 || !is(tokens.get(index.checked_sub(2)?)?, "mod") {
            return None;
        }
        modules.push(word(tokens.get(index - 1)?)?);
        for attr in scan.iter(attributes(tokens, index - 2, true)) {
            if guards.len() == 4 {
                return None;
            }
            guards.push(rust_guard(attr.ok()?)?);
        }
        parent = tokens[index].parent;
    }
    modules.reverse();
    Some((modules.join("::"), guards))
}

fn csharp_scope(tokens: &[Token<'_>], start: usize, scan: &ScanBudget<'_>) -> Option<String> {
    let class = tokens.get(start)?.parent?;
    if !is(tokens.get(class.checked_sub(2)?)?, "class") {
        return None;
    }
    let class_name = word(tokens.get(class - 1)?)?;
    let mut namespace = None;
    for item in scan.iter(tokens[..class].iter().enumerate().rev()) {
        let (index, token) = item.ok()?;
        if token.parent.is_none() && is(token, "namespace") {
            namespace = Some(index);
            break;
        }
    }
    let Some(namespace) = namespace else {
        return tokens[class]
            .parent
            .is_none()
            .then(|| class_name.to_owned());
    };
    let mut at = namespace + 1;
    let mut name = String::new();
    loop {
        scan.charge_matches(1).ok()?;
        name.push_str(word(tokens.get(at)?)?);
        if name.len() > 120 {
            return None;
        }
        at += 1;
        if !is(tokens.get(at)?, ".") {
            break;
        }
        name.push('.');
        at += 1;
    }
    if !(is(tokens.get(at)?, "{") && tokens[class].parent == Some(at)
        || is(tokens.get(at)?, ";") && tokens[class].parent.is_none())
    {
        return None;
    }
    name.push('.');
    name.push_str(class_name);
    Some(name)
}

fn csharp_guards(
    tokens: &[Token<'_>],
    start: u32,
    end: u32,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Site>> {
    let mut stack = Vec::<(Site, bool)>::new();
    for item in scan.iter(tokens.iter().enumerate().take_while(|(_, t)| t.line <= end)) {
        let (index, token) = item.ok()?;
        if !is(token, "#") {
            continue;
        }
        let head = tokens.get(index + 1).filter(|t| t.line == token.line)?;
        if matches!(head.text, "nullable" | "pragma" | "region" | "endregion") {
            continue;
        }
        if token.line >= start {
            return None;
        }
        let tail = scan.iter(tokens[index + 2..].iter().take_while(|t| t.line == token.line).take(3))
            .collect::<Result<Vec<_>, _>>().ok()?;
        match (head.text, tail.as_slice()) {
            ("if", [cond]) if stack.len() < 4 => stack.push((
                Site {
                    label: word(cond)?.to_owned(),
                    line: token.line,
                },
                false,
            )),
            ("if", [neg, cond]) if stack.len() < 4 && is(neg, "!") => stack.push((
                Site {
                    label: format!("!{}", word(cond)?),
                    line: token.line,
                },
                false,
            )),
            ("else", []) => {
                let (site, flipped) = stack.last_mut()?;
                if *flipped {
                    return None;
                }
                *flipped = true;
                site.label = match site.label.strip_prefix('!') {
                    Some(unnegated) => unnegated.to_owned(),
                    None => format!("!{}", site.label),
                };
                site.line = token.line;
            }
            ("endif", []) => {
                stack.pop()?;
            }
            _ => return None,
        }
    }
    scan.iter(stack).map(|item| item.map(|(site, _)| site)).collect::<Result<Vec<_>, _>>().ok()
}

struct Entry<'a> {
    short: &'a str,
    qualified: String,
    declaration: u32,
    body: usize,
    attrs_match: bool,
    guards: Vec<Site>,
}

fn entry<'a>(
    tokens: &[Token<'a>],
    i: usize,
    rust: bool,
    selector: &str,
    scan: &ScanBudget<'_>,
) -> Option<Entry<'a>> {
    let marker = if rust { "test" } else { "Fact" };
    let mut attrs = Vec::new();
    let mut test = false;
    for attr in scan.iter(attributes(tokens, i, rust)) {
        if attrs.len() == 7 {
            return None;
        }
        let attr = attr.ok()?;
        test |= pattern(attr, &[marker]);
        attrs.push(attr);
    }
    if !test {
        return None;
    }
    let (name_index, separator, owner, mut guards) = if rust {
        if !is(tokens.get(i)?, "fn") {
            return None;
        }
        let (owner, guards) = rust_scope(tokens, i, scan)?;
        (i + 1, "::", owner, guards)
    } else {
        let head = tokens.get(i..i + 2)?;
        let name_at = if pattern(head, &["public", "void"]) {
            i + 2
        } else if pattern(tokens.get(i..i + 3)?, &["public", "async", "Task"]) {
            i + 3
        } else {
            return None;
        };
        (name_at, ".", csharp_scope(tokens, i, scan)?, Vec::new())
    };
    let mut attrs_match = false;
    for attr in scan.iter(attrs) {
        let attr = attr.ok()?;
        if pattern(attr, &[marker]) {
            continue;
        }
        if rust {
            guards.push(rust_guard(attr)?);
        } else {
            if !attr.first().is_some_and(|token| is(token, "Trait")) {
                return None;
            }
            attrs_match |= trait_matches(attr, selector);
        }
    }
    let short = word(tokens.get(name_index)?)?;
    let body = name_index + 3;
    if !pattern(tokens.get(name_index + 1..=body)?, &["(", ")", "{"]) {
        return None;
    }
    let qualified = if owner.is_empty() {
        short.to_owned()
    } else {
        format!("{owner}{separator}{short}")
    };
    let declaration = tokens[i].line;
    if !rust {
        guards = csharp_guards(
            tokens,
            declaration,
            tokens[close_index(tokens, body)?].line,
            scan,
        )?;
    }
    if guards.len() > 4 || !safe_token(&qualified, 120) {
        return None;
    }
    Some(Entry {
        short,
        qualified,
        declaration,
        body,
        attrs_match,
        guards,
    })
}

fn setup_label(tokens: &[Token<'_>], index: usize, rust: bool, scan: &ScanBudget<'_>) -> Option<String> {
    let token = tokens.get(index)?;
    let paren = token.parent.is_some_and(|p| is(&tokens[p], "("));
    if paren && literal(token).is_some_and(|value| value.len() <= 32 && !secret_marker(value)) {
        return Some("string literal".to_owned());
    }
    let current = word(token)?;
    if !safe_token(current, 32) {
        return None;
    }
    if paren && (matches!(current, "true" | "false") || current.bytes().all(|b| b.is_ascii_digit()))
    {
        for prev in scan.iter(tokens[..index].iter().rev().take(4)) {
            let prev = prev.ok()?;
            if prev.line == token.line && (secret_marker(prev.text) || prev.text.eq_ignore_ascii_case("pin")) {
                return None;
            }
        }
        return Some(if current.len() <= 6 {
            current.to_owned()
        } else {
            "integer literal".to_owned()
        });
    }
    if !rust && index > 0 && is(&tokens[index - 1], "new") && is(tokens.get(index + 1)?, "(") {
        return Some(format!("new {current}"));
    }
    let join = if rust { "::" } else { "." };
    let next = tokens.get(index + 1)?;
    let member = word(tokens.get(index + 2)?)?;
    if is(next, join) && current.starts_with(|c: char| c.is_ascii_uppercase()) {
        if rust && member == "new" && is(tokens.get(index + 3)?, "(") {
            return Some(format!("{current}::new"));
        }
        let call = tokens
            .get(index + 3)
            .is_some_and(|t| is(t, "(") || is(t, join));
        if paren && member.starts_with(|c: char| c.is_ascii_uppercase()) && !call {
            return Some(format!("{current}{join}{member}"));
        }
    }
    None
}

pub(super) fn locate(
    text: &str,
    selector: &str,
    rust: bool,
    seen: Option<&BTreeSet<u32>>,
    scan: &ScanBudget<'_>,
) -> Option<Test> {
    let format = if rust { TextFormat::Rust } else { TextFormat::CSharp };
    let spans = structural_spans(text.trim_start_matches('\u{feff}').as_bytes(), format, scan).ok()?;
    let projected = projection::assemble(&spans, scan, |operand| {
        let original = operand.text;
        if original.contains(['\r', '\n']) {
            return Some("r\"\"".to_owned());
        }
        match operand.kind {
            OperandKind::RustString | OperandKind::RustChar => Some(original.to_owned()),
            OperandKind::CSharpString { verbatim: false, interpolated: false } => {
                Some(format!("\"{original}\""))
            }
            // Unsupported operands must stay opaque to the second, structural token pass.
            _ => Some("r\"\"".to_owned()),
        }
    })?;
    let tokens = lex_budgeted(&projected, scan)?;
    let mut count = 0;
    let mut matched = None;
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if token.opaque || (!rust && !is(token, "public")) || (rust && !is(token, "fn")) {
            continue;
        }
        let Some(entry) = entry(&tokens, i, rust, selector, scan) else {
            continue;
        };
        count += 1;
        if count > MAX_TESTS {
            return None;
        }
        let close = close_index(&tokens, entry.body)?;
        if seen.is_some_and(|lines| {
            lines
                .range(entry.declaration..=tokens[close].line)
                .next()
                .is_none()
        }) {
            continue;
        }
        let mut asserts = Vec::new();
        let mut inputs = Vec::<Site>::new();
        let mut named = entry.attrs_match || name_matches(entry.short, &entry.qualified, selector);
        let mut over = false;
        let mut at = entry.body + 1;
        while at < close {
            scan.charge_matches(1).ok()?;
            let tp = &tokens[at];
            if tp.parent == Some(entry.body) && !tp.opaque {
                let assertion = if rust
                    && matches!(tp.text, "assert" | "assert_eq" | "assert_ne")
                    && tokens.get(at + 1).is_some_and(|t| is(t, "!"))
                {
                    Some(at + 2)
                } else if !rust
                    && is(tp, "Assert")
                    && tokens.get(at + 1).is_some_and(|t| is(t, "."))
                    && tokens.get(at + 2).and_then(word).is_some()
                {
                    Some(at + 3)
                } else {
                    None
                };
                if let Some(open) = assertion
                    && is(tokens.get(open)?, "(")
                {
                    let end = close_index(&tokens, open)?;
                    if asserts.len() == 4 {
                        over = true;
                    } else {
                        asserts.push(tp.line);
                    }
                    for item in scan.iter(&tokens[open + 1..end]) {
                        let argument = item.ok()?;
                        named |=
                            argument.parent == Some(open) && literal(argument) == Some(selector);
                    }
                    at = end + 1;
                    continue;
                }
            }
            if let Some(label) = setup_label(&tokens, at, rust, scan)
                && label.len() <= 32
                && !inputs.iter().any(|site| site.label == label)
            {
                if inputs.len() == MAX_INPUTS {
                    over = true;
                } else {
                    inputs.push(Site {
                        label,
                        line: tp.line,
                    });
                }
            }
            at += 1;
        }
        if named && !asserts.is_empty() {
            if matched.is_some() || over {
                return None;
            }
            matched = Some(Test {
                name: entry.qualified,
                line: entry.declaration,
                inputs,
                assertions: asserts,
                guards: entry.guards,
            });
        }
    }
    matched
}
