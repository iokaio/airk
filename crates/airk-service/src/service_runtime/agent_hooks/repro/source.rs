// SPDX-License-Identifier: Apache-2.0
//! Syntactic xUnit and libtest entry points and their local setup sites.

use super::super::{
    projection,
    text::{OperandKind, TextFormat, structural_spans},
};
use super::ScanBudget;
use crate::service_runtime::agent_hooks::behavior::syntax::{
    Kind, Token, declaration_conditional_ranges, lex_budgeted, lex_rust_declarations, name_shadowed,
};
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
) -> impl Iterator<Item = (usize, &'a [Token<'text>])> {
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
        Some((open, tokens.get(open + 1..end)?))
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
    quoted: &mut Vec<usize>,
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
        let mut start = index - 2;
        if let Some(previous) = start.checked_sub(1) {
            if is(&tokens[previous], "pub") {
                start = previous;
            } else if is(&tokens[previous], ")") {
                let visibility = tokens[previous].close.checked_sub(1)?;
                if is(&tokens[visibility], "pub") {
                    start = visibility;
                }
            }
        }
        for attr in scan.iter(attributes(tokens, start, true)) {
            if guards.len() == 4 {
                return None;
            }
            let (bracket, attr) = attr.ok()?;
            guards.push(rust_guard(attr)?);
            quoted.push(bracket);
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

fn csharp_directives(tokens: &[Token<'_>], end: u32, scan: &ScanBudget<'_>) -> Option<()> {
    for item in scan.iter(tokens.iter().enumerate().take_while(|(_, t)| t.line <= end)) {
        let (index, token) = item.ok()?;
        if is(token, "#") {
            let head = tokens.get(index + 1).filter(|t| t.line == token.line)?;
            if !matches!(head.text, "nullable" | "pragma" | "region" | "endregion") {
                return None;
            }
        }
    }
    Some(())
}

fn csharp_fact_unshadowed(tokens: &[Token<'_>], scan: &ScanBudget<'_>) -> Option<()> {
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if is(token, "using") && tokens.get(i + 1).is_some_and(|t| is(t, "static"))
            || is(token, "FactAttribute")
        {
            return None;
        }
        // Only the literal attribute use is supported. Other uses may declare
        // or import a different binding for the name.
        if is(token, "Fact")
            && !matches!(i.checked_sub(1).and_then(|j| tokens.get(j)), Some(t) if is(t, "["))
        {
            return None;
        }
    }
    Some(())
}

struct Entry<'a> {
    short: &'a str,
    qualified: String,
    declaration: u32,
    body: usize,
    attrs_match: bool,
    guards: Vec<Site>,
    quoted: Vec<usize>,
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
        let (bracket, attr) = attr.ok()?;
        test |= pattern(attr, &[marker]);
        attrs.push((bracket, attr));
    }
    if !test {
        return None;
    }
    let mut quoted = Vec::new();
    let (name_index, separator, owner, mut guards) = if rust {
        if !is(tokens.get(i)?, "fn") {
            return None;
        }
        let (owner, guards) = rust_scope(tokens, i, scan, &mut quoted)?;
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
        let (bracket, attr) = attr.ok()?;
        if pattern(attr, &[marker]) {
            continue;
        }
        if rust {
            guards.push(rust_guard(attr)?);
            quoted.push(bracket);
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
        csharp_directives(tokens, tokens[close_index(tokens, body)?].line, scan)?;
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
        quoted,
    })
}

fn setup_label(
    tokens: &[Token<'_>],
    index: usize,
    rust: bool,
    scan: &ScanBudget<'_>,
) -> Option<String> {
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
            if prev.line == token.line
                && (secret_marker(prev.text) || prev.text.eq_ignore_ascii_case("pin"))
            {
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
    let text = text.trim_start_matches('\u{feff}');
    let projected;
    let tokens = if rust {
        // A recipe may cite supported guards, so retain the declaration and its unevaluated
        // attributes. The shared ranges below exclude any condition the recipe cannot quote.
        if name_shadowed(text, "test", scan)? {
            return None;
        }
        let tokens = lex_rust_declarations(text, scan)?;
        for item in scan.iter(tokens.windows(3)) {
            if pattern(item.ok()?, &["macro_rules", "!", "test"]) {
                return None;
            }
        }
        tokens
    } else {
        let spans = structural_spans(text.as_bytes(), TextFormat::CSharp, scan).ok()?;
        if spans.csharp_conditionals {
            return None;
        }
        for span in scan.iter(&spans.live) {
            let code = span.ok()?.text;
            if code.contains("\\u") || code.contains("\\U") {
                return None;
            }
        }
        projected = projection::assemble(&spans, scan, |operand| {
            let original = operand.text;
            if !original.contains(['\r', '\n'])
                && matches!(
                    operand.kind,
                    OperandKind::CSharpString {
                        verbatim: false,
                        interpolated: false
                    }
                )
            {
                Some(format!("\"{original}\""))
            } else {
                // Unsupported operands stay opaque to the second token pass.
                Some("r\"\"".to_owned())
            }
        })?;
        let tokens = lex_budgeted(&projected, scan)?;
        csharp_fact_unshadowed(&tokens, scan)?;
        tokens
    };
    let mut entries = Vec::new();
    let mut quoted = BTreeSet::new();
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if token.opaque || (!rust && !is(token, "public")) || (rust && !is(token, "fn")) {
            continue;
        }
        let Some(entry) = entry(&tokens, i, rust, selector, scan) else {
            continue;
        };
        if entries.len() == MAX_TESTS {
            return None;
        }
        for bracket in scan.iter(&entry.quoted) {
            quoted.insert(*bracket.ok()?);
        }
        entries.push((i, entry));
    }

    let ranges = if rust {
        declaration_conditional_ranges(&tokens, scan, |bracket| quoted.contains(&bracket))?
    } else {
        Vec::new()
    };
    let mut ranges = ranges.into_iter().peekable();
    let mut matched = None;
    for item in scan.iter(entries) {
        let (i, entry) = item.ok()?;
        let close = close_index(&tokens, entry.body)?;
        while ranges.peek().is_some_and(|range| range.end <= i) {
            scan.charge_matches(1).ok()?;
            ranges.next()?;
        }
        if ranges.peek().is_some_and(|range| range.start <= close) {
            continue;
        }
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
