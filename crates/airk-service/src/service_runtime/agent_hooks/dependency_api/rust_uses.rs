// SPDX-License-Identifier: Apache-2.0
//! Local syntactic use sites. A derived receiver is never a type assertion.

use super::super::{
    behavior::syntax::{Kind, Token, name_shadowed},
    budget::ScanBudget,
    text::span_range,
};
use super::manifests::atom;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Unknown,
    Declared,
    Derived,
}

pub(super) struct UseSite<'a> {
    pub(super) line: u32,
    pub(super) method: &'a str,
    pub(super) derived: bool,
}

fn word(token: &Token<'_>) -> bool {
    token.kind == Kind::Word && atom(token.text)
}

/// An operand is read only when no text removed by the live reader splits `tokens[from..to]`.
fn intact(tokens: &[Token<'_>], from: usize, to: usize) -> bool {
    tokens
        .get(from + 1..to)
        .is_some_and(|rest| rest.iter().all(|token| !token.gapped))
}

fn qualified<'a>(tokens: &[Token<'a>], start: usize, alias: &str) -> Option<(usize, &'a str)> {
    if tokens.get(start)?.text != alias || tokens.get(start + 1)?.text != "::" {
        return None;
    }
    let (mut index, mut depth) = (start + 2, 1);
    while tokens.get(index).is_some_and(word)
        && tokens
            .get(index + 1)
            .is_some_and(|token| token.text == "::")
    {
        index += 2;
        depth += 1;
        if depth == 5 {
            return None;
        }
    }
    (depth >= 2 && tokens.get(index).is_some_and(word) && tokens.get(index + 1)?.text == "(")
        .then(|| (index, tokens[index].text))
        .filter(|&(end, _)| intact(tokens, start, end + 2))
}

type Bindings<'a> = BTreeMap<(Option<usize>, &'a str), Origin>;

fn lookup(
    tokens: &[Token<'_>],
    bindings: &Bindings<'_>,
    mut scope: Option<usize>,
    name: &str,
) -> Origin {
    loop {
        if let Some(origin) = bindings.get(&(scope, name)) {
            return *origin;
        }
        let Some(parent) = scope else {
            return Origin::Unknown;
        };
        scope = tokens[parent].parent;
    }
}

fn named_type(tokens: &[Token<'_>], mut index: usize, alias: &str) -> bool {
    if tokens.get(index).is_some_and(|token| token.text == "&") {
        index += 1;
        if tokens.get(index).is_some_and(|token| token.text == "mut") {
            index += 1;
        }
    }
    matches!(tokens.get(index..index + 3), Some([name, colon, ty])
        if name.text == alias && colon.text == "::" && word(ty) && intact(tokens, index, index + 3))
}

fn parameters<'a>(
    source: &'a str,
    tokens: &[Token<'a>],
    start: usize,
    alias: &str,
    bindings: &mut Bindings<'a>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let Some([function, args]) = tokens.get(start + 1..start + 3) else {
        return Some(());
    };
    if !word(function) || args.text != "(" || args.close <= start {
        return Some(());
    }
    let Some(body) = (args.close + 1..tokens.len()).find(|&i| {
        tokens[i].parent == tokens[start].parent && matches!(tokens[i].text, "{" | ";" | "}")
    }) else {
        return Some(());
    };
    if tokens[body].text != "{" {
        return Some(());
    }
    for item in scan.iter(start + 3..args.close) {
        let i = item.ok()?;
        if tokens[i].parent == Some(start + 2) && word(&tokens[i]) && tokens[i + 1].text == ":" {
            let origin = if named_type(tokens, i + 2, alias)
                && !receiver_shadowed(source, tokens, i, scan)?
            {
                Origin::Declared
            } else {
                Origin::Unknown
            };
            bindings.insert((Some(body), tokens[i].text), origin);
        }
    }
    Some(())
}

fn local<'a>(
    source: &'a str,
    tokens: &[Token<'a>],
    start: usize,
    alias: &str,
    bindings: &mut Bindings<'a>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let mut variable = start + 1;
    if tokens
        .get(variable)
        .is_some_and(|token| token.text == "mut")
    {
        variable += 1;
    }
    let [name, marker] = tokens.get(variable..variable + 2)? else {
        return None;
    };
    // A non-simple pattern can replace the receiver without preserving its origin.
    if !word(name) || !matches!(marker.text, ":" | "=" | ";") {
        return None;
    }
    let scope = tokens[start].parent;
    let origin = match marker.text {
        ":" if named_type(tokens, variable + 2, alias) => Origin::Declared,
        "=" => {
            let first = variable + 2;
            let qualified = qualified(tokens, first, alias).is_some();
            let from_receiver = matches!(tokens.get(first..first + 4), Some([receiver, dot, method, open])
                if word(receiver) && dot.text == "." && word(method) && open.text == "("
                    && intact(tokens, first, first + 4)
                    && lookup(tokens, bindings, scope, receiver.text) != Origin::Unknown);
            if qualified || from_receiver {
                Origin::Derived
            } else {
                Origin::Unknown
            }
        }
        _ => Origin::Unknown,
    };
    let origin = if origin != Origin::Unknown && receiver_shadowed(source, tokens, variable, scan)?
    {
        Origin::Unknown
    } else {
        origin
    };
    bindings.insert((scope, name.text), origin);
    Some(())
}

// Mask only spellings whose role this reader has already established. Keep
// the surrounding Rust intact so the shared reader sees competing bindings.
fn shadowed_except<'a>(
    source: &'a str,
    name: &str,
    proven: impl IntoIterator<Item = &'a str>,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let mut masked = None;
    for token in scan.iter(proven) {
        let range = span_range(source, token.ok()?)?;
        masked.get_or_insert_with(|| source.as_bytes().to_vec())[range].fill(b' ');
    }
    let source = match &masked {
        Some(masked) => std::str::from_utf8(masked).ok()?,
        None => source,
    };
    name_shadowed(source, name, scan)
}

fn receiver_shadowed(
    source: &str,
    tokens: &[Token<'_>],
    binding: usize,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let name = tokens[binding].text;
    let mut proven = vec![tokens[binding].raw];
    for item in scan.iter(tokens.windows(3)) {
        let [borrow, modifier, receiver] = item.ok()? else {
            continue;
        };
        if borrow.text == "&"
            && modifier.text == "mut"
            && receiver.kind == Kind::Word
            && receiver.text == name
        {
            // A mutable borrow does not declare a name. Retain the name itself
            // so the shared rule still checks a reference inside a pattern.
            proven.push(modifier.raw);
        }
    }
    shadowed_except(source, name, proven, scan)
}

fn dependency_shadowed(
    source: &str,
    tokens: &[Token<'_>],
    alias: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let mut type_paths = Vec::new();
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if matches!(token.text, ")" | "]" | "}")
            && !tokens[token.close].opaque
            && tokens
                .get(i + 1)
                .is_some_and(|next| next.text == "=" && !next.opaque)
        {
            // A destructuring assignment can change more than one receiver.
            return Some(true);
        }
        if token.kind != Kind::Word {
            continue;
        }
        // The lexer normalizes the spelling and keeps the raw origin.
        if token.raw.starts_with("r#") {
            return Some(true);
        }
        if token.text == alias
            && i > 0
            && matches!(tokens[i - 1].text, ":" | "&" | "mut")
            && tokens.get(i + 1).is_some_and(|next| next.text == "::")
        {
            // A dependency path used as a parameter's type is a reference.
            type_paths.push(token.raw);
        }
    }
    shadowed_except(source, alias, type_paths, scan)
}

pub(super) fn uses<'a>(
    source: &'a str,
    tokens: &[Token<'a>],
    alias: &str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<UseSite<'a>>> {
    if dependency_shadowed(source, tokens, alias, scan)? {
        return None;
    }
    let mut seen = Vec::new();
    let mut bindings = Bindings::new();
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if token.kind != Kind::Word || token.opaque {
            continue;
        }
        match token.text {
            "fn" => parameters(source, tokens, i, alias, &mut bindings, scan)?,
            "let" => local(source, tokens, i, alias, &mut bindings, scan)?,
            _ => (),
        }
        if tokens.get(i + 1).is_some_and(|next| next.text == "=")
            && i > 0
            && !matches!(tokens[i - 1].text, "let" | "mut" | "." | "::")
        {
            bindings.insert((token.parent, token.text), Origin::Unknown);
        }
        if token.text == alias
            && (i == 0 || !matches!(tokens[i - 1].text, "::" | "." | "fn"))
            && let Some((end, method)) = qualified(tokens, i, alias)
        {
            seen.push(UseSite {
                line: tokens[end].line,
                method,
                derived: false,
            });
        }
        if let Some([dot, method, open]) = tokens.get(i + 1..i + 4)
            && dot.text == "."
            && word(method)
            && open.text == "("
            && intact(tokens, i, i + 4)
        {
            let origin = lookup(tokens, &bindings, token.parent, token.text);
            if origin != Origin::Unknown {
                seen.push(UseSite {
                    line: method.line,
                    method: method.text,
                    derived: origin == Origin::Derived,
                });
            }
        }
    }
    Some(seen)
}
