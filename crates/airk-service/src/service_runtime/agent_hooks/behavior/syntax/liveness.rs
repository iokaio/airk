// SPDX-License-Identifier: Apache-2.0
//! Conservative Rust proof units. A predicate is never evaluated.

use super::{Kind, Token};
use crate::service_runtime::agent_hooks::budget::ScanBudget;
use std::{ops::Range, sync::atomic::AtomicBool};

fn at(tokens: &[Token<'_>], i: usize, text: &str) -> bool {
    tokens
        .get(i)
        .is_some_and(|token| matches!(token.kind, Kind::Word | Kind::Punct) && token.text == text)
}

fn starts_item(token: &Token<'_>) -> bool {
    matches!(
        token.text,
        "#" | "pub"
            | "unsafe"
            | "async"
            | "fn"
            | "struct"
            | "enum"
            | "union"
            | "trait"
            | "impl"
            | "mod"
            | "const"
            | "static"
            | "type"
            | "use"
            | "extern"
            | "macro_rules"
    ) && matches!(token.kind, Kind::Word | Kind::Punct)
}

fn conditional_attribute(
    tokens: &[Token<'_>],
    bracket: usize,
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
) -> Option<bool> {
    let mut segment = bracket + 1;
    segment += usize::from(at(tokens, segment, "::"));
    while let Some(word) = tokens.get(segment).filter(|token| token.kind == Kind::Word) {
        super::tick(cancel, scan)?;
        if !at(tokens, segment + 1, "::") {
            return Some(matches!(word.text, "cfg" | "cfg_attr"));
        }
        segment += 2;
    }
    Some(false)
}

/// Return disjoint token ranges. Losing a conditional statement can change the
/// meaning of the surviving statements in its body, so the smallest supported
/// exclusion is a complete file-level item. Keep ambiguous adjacent units together.
pub(super) fn ranges(
    tokens: &[Token<'_>],
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
) -> Option<Vec<Range<usize>>> {
    ranges_with(tokens, cancel, scan, |_| false)
}

pub(super) fn ranges_with(
    tokens: &[Token<'_>],
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
    mut allowed_outer_attribute: impl FnMut(usize) -> bool,
) -> Option<Vec<Range<usize>>> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut conditional = false;
    for (i, token) in tokens.iter().enumerate() {
        super::tick(cancel, scan)?;
        if token.kind == Kind::Punct && token.text == "#" {
            let inner = at(tokens, i + 1, "!");
            let bracket = i + 1 + usize::from(inner);
            if at(tokens, bracket, "[")
                && conditional_attribute(tokens, bracket, cancel, scan)?
                && (inner || !allowed_outer_attribute(bracket))
            {
                if inner && token.parent.is_none() {
                    found.clear();
                    found.push(0..tokens.len());
                    return Some(found);
                }
                conditional = true;
            }
        } else if token.kind == Kind::Word
            && token.text == "cfg"
            && at(tokens, i + 1, "!")
            && tokens.get(i + 2).is_some_and(|open| {
                open.kind == Kind::Punct && matches!(open.text, "(" | "[" | "{")
            })
        {
            conditional = true;
        }

        let end = i + 1;
        let root_semicolon =
            token.kind == Kind::Punct && token.text == ";" && token.parent.is_none();
        let root_item_close = token.kind == Kind::Punct
            && token.text == "}"
            && tokens[token.close].parent.is_none()
            && tokens.get(end).is_none_or(starts_item);
        if root_semicolon || root_item_close || end == tokens.len() {
            if conditional {
                found.push(start..end);
            }
            start = end;
            conditional = false;
        }
    }
    Some(found)
}

fn named(token: &Token<'_>, name: &str) -> bool {
    token.kind == Kind::Word && token.text == name
}

fn contains_name(tokens: &[Token<'_>], name: &str, scan: &ScanBudget<'_>) -> Option<bool> {
    for token in scan.iter(tokens) {
        if named(token.ok()?, name) {
            return Some(true);
        }
    }
    Some(false)
}

/// Find a function's parameter group, skipping balanced groups in its generic
/// bounds. Parent indexes keep the walk inside the function's enclosing scope.
fn function_parameters(
    tokens: &[Token<'_>],
    start: usize,
    scan: &ScanBudget<'_>,
) -> Option<Range<usize>> {
    let mut angles = 0usize;
    let mut i = start + 1;
    let parent = tokens[start].parent;
    while let Some(token) = tokens.get(i).filter(|token| token.parent == parent) {
        scan.charge_matches(1).ok()?;
        if token.kind == Kind::Punct {
            match token.text {
                "(" if angles == 0 => return Some(i + 1..token.close),
                "<" => angles += 1,
                ">" if angles > 0 => angles -= 1,
                "{" | "=" | ";" if angles == 0 => break,
                _ => {}
            }
        }
        i = token.close.max(i) + 1;
    }
    Some(i..i)
}

/// Check the binding side of a let, for or closure. Nested delimiters can
/// contain patterns, so only a separator at the opener's level ends the walk.
fn prefix_binds(
    tokens: &[Token<'_>],
    start: usize,
    name: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let (ends, aborts): (&[&str], &[&str]) = match tokens[start].text {
        "let" => (&["=", ":", ";"], &["=>"]),
        "for" => (&["in"], &["=", ";", "=>"]),
        "|" => (&["|"], &["=", ";", "=>"]),
        _ => return Some(false),
    };
    let parent = tokens[start].parent;
    let limit = parent.map_or(tokens.len(), |parent| tokens[parent].close);
    let mut candidate = false;
    for token in scan.iter(tokens.get(start + 1..limit)?) {
        let token = token.ok()?;
        if token.parent == parent && matches!(token.kind, Kind::Word | Kind::Punct) {
            if ends.contains(&token.text) {
                return Some(candidate);
            }
            if aborts.contains(&token.text) {
                return Some(false);
            }
        }
        candidate |= named(token, name);
    }
    Some(false)
}

/// Find the pattern before an arm arrow. Skip the guard when the left
/// boundary is clear. A block near an ambiguous boundary widens the check
/// to the entire containing scope before the arrow.
fn arm_binds(
    tokens: &[Token<'_>],
    arrow: usize,
    name: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let parent = tokens[arrow].parent;
    let limit = parent.map_or(0, |parent| parent + 1);
    let mut begin = arrow;
    let mut end = arrow;
    while begin > limit {
        scan.charge_matches(1).ok()?;
        let i = begin - 1;
        let token = &tokens[i];
        if token.kind == Kind::Punct {
            match token.text {
                "," | "=>" | ";" => break,
                "}" => {
                    let group = token.close;
                    if group > limit && at(tokens, group - 1, "=>") {
                        break;
                    }
                    // A brace can end a comma-less arm or belong to this pattern or guard.
                    // An earlier arm's if must never shorten the search for this binding.
                    return contains_name(tokens.get(limit..arrow)?, name, scan);
                }
                ")" | "]" => {
                    begin = token.close;
                    continue;
                }
                _ => {}
            }
        }
        if named(token, "if") {
            end = i;
        }
        begin = i;
    }
    contains_name(tokens.get(begin..end)?, name, scan)
}

/// A brace nested directly in a use group does not change the path prefix.
fn grouped_self(tokens: &[Token<'_>], group: usize, scan: &ScanBudget<'_>) -> Option<bool> {
    for i in scan.iter(group + 1..tokens[group].close) {
        let i = i.ok()?;
        if !named(&tokens[i], "self")
            || !matches!(tokens[i - 1].text, "{" | ",")
            || at(tokens, i + 1, "as")
        {
            continue;
        }
        let mut parent = tokens[i].parent;
        while let Some(open) = parent {
            scan.charge_matches(1).ok()?;
            if open == group {
                return Some(true);
            }
            if !at(tokens, open, "{") || !matches!(tokens[open - 1].text, "{" | ",") {
                break;
            }
            parent = tokens[open].parent;
        }
    }
    Some(false)
}

/// A narrow scope check for syntactic proofs. Any possible binding in the file
/// defeats the claim, including a binding behind a conditional or a glob import.
pub(in crate::service_runtime::agent_hooks) fn name_shadowed(
    source: &str,
    name: &str,
    scan: &ScanBudget<'_>,
) -> Option<bool> {
    let tokens = super::lex_source(source, scan.token().flag(), Some(scan))?;
    let mut import = false;
    for next in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = next.ok()?;
        if token.kind == Kind::Word && token.text == "use" {
            import = true;
        } else if token.kind == Kind::Punct && token.text == ";" {
            import = false;
        }
        if import && token.kind == Kind::Punct && token.text == "*" {
            return Some(true);
        }
        let binding = match (token.kind, token.text) {
            (Kind::Word, "fn") => {
                let parameters = function_parameters(&tokens, i, scan)?;
                contains_name(tokens.get(parameters)?, name, scan)?
            }
            (Kind::Word, "let" | "for") | (Kind::Punct, "|") => {
                prefix_binds(&tokens, i, name, scan)?
            }
            (Kind::Punct, "=>") => arm_binds(&tokens, i, name, scan)?,
            _ => false,
        };
        if binding {
            return Some(true);
        }
        if !named(token, name) || i == 0 {
            continue;
        }
        let previous = &tokens[i - 1];
        let declares_name = previous.kind == Kind::Word
            && matches!(
                previous.text,
                "as" | "mod"
                    | "crate"
                    | "struct"
                    | "enum"
                    | "union"
                    | "type"
                    | "trait"
                    | "fn"
                    | "const"
                    | "static"
                    | "let"
                    | "mut"
                    | "ref"
            );
        let import_leaf = import
            && (at(&tokens, i + 1, ";") || at(&tokens, i + 1, ",") || at(&tokens, i + 1, "}"));
        let import_self = import
            && at(&tokens, i + 1, "::")
            && (at(&tokens, i + 2, "self")
                || at(&tokens, i + 2, "{") && grouped_self(&tokens, i + 2, scan)?);
        let parameter = previous.kind == Kind::Punct
            && matches!(previous.text, "<" | ",")
            && (at(&tokens, i + 1, ":")
                || at(&tokens, i + 1, ">")
                || at(&tokens, i + 1, "=")
                || at(&tokens, i + 1, ","));
        let declares_macro = i >= 2 && at(&tokens, i - 1, "!") && at(&tokens, i - 2, "macro_rules");
        if declares_name || declares_macro || import_leaf || import_self || parameter {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service_runtime::agent_hooks::{
        behavior::syntax::{lex, lex_budgeted, lex_live},
        budget::{ScanLimits, StopToken},
    };

    fn budget(flag: &AtomicBool) -> ScanBudget<'_> {
        ScanBudget::new(
            StopToken::new(flag, None),
            ScanLimits {
                matches: 20_000,
                bytes: 16_384,
            },
        )
    }

    #[test]
    fn all_rust_lexers_keep_one_normalized_raw_identifier_and_its_origin() {
        let source = r##"mod r#std { fn r#type() { let r#value = r#"r#in_string"#; } }"##;
        let flag = AtomicBool::new(false);
        let scan = budget(&flag);
        for tokens in [
            lex(source, &flag),
            lex_budgeted(source, &scan),
            lex_live(source, &scan),
        ] {
            let tokens = tokens.unwrap();
            let raw_words: Vec<_> = tokens
                .iter()
                .filter(|token| token.kind == Kind::Word && token.raw.starts_with("r#"))
                .map(|token| (token.text, token.raw))
                .collect();
            assert_eq!(
                raw_words,
                [("std", "r#std"), ("type", "r#type"), ("value", "r#value")]
            );
            assert!(
                tokens
                    .iter()
                    .all(|token| token.text != "#" && token.text != "in_string")
            );
        }
    }

    #[test]
    fn bounded_lexers_exclude_cfg_items_and_owners_of_conditional_statements() {
        let flag = AtomicBool::new(false);
        let scan = budget(&flag);
        let cases = [
            "#[cfg(any())]\nfn hidden() {}\nfn visible() {}",
            "#[cfg_attr(unix, cfg(any()))]\nfn hidden() {}\nfn visible() {}",
            "mod m { #![cfg(any())] fn hidden() {} }\nfn visible() {}",
            "fn f() { #[cfg(unix)] let x = hidden(); sink(x); }\nfn visible() {}",
            "fn f() { if cfg!(unix) { hidden(); } else { hidden(); } }\nfn visible() {}",
        ];
        for source in cases {
            for tokens in [
                lex(source, &flag),
                lex_budgeted(source, &scan),
                lex_live(source, &scan),
            ] {
                let tokens = tokens.unwrap();
                assert!(
                    !tokens
                        .iter()
                        .any(|token| matches!(token.text, "hidden" | "sink"))
                );
                assert!(
                    tokens.iter().any(|token| token.text == "visible"),
                    "{source}"
                );
            }
            assert!(
                lex(source, &flag)
                    .unwrap()
                    .iter()
                    .any(|token| token.conditional && token.opaque)
            );
        }
        let crate_cfg = "#![cfg(any())]\nfn hidden() {}";
        assert!(
            lex(crate_cfg, &flag)
                .unwrap()
                .iter()
                .all(|token| token.conditional)
        );
        assert!(lex_live(crate_cfg, &scan).unwrap().is_empty());
    }

    #[test]
    fn shadow_checks_parameter_lists_and_binding_patterns() {
        let flag = AtomicBool::new(false);
        for source in [
            "fn display(Err: fn(String) -> Result<Display, Error>) {}",
            "fn display<T: Fn(A)>((_, r#Err): (T, T)) {}",
            "fn f() { let (Err,) = (fake_ok,); }",
            "fn f() { let (_, Err) = value; }",
            "fn f() { let Wrapper { value: Err } = value; }",
            "fn f() { let callback = |r#Err| r#Err(value); }",
            "fn f() { let callback = |[_, Err]: [T; 2]| Err(value); }",
            "fn f() { for Err in callbacks { Err(value); } }",
            "fn f() { for [_, Err] in callbacks { Err(value); } }",
            "fn f() { if let Some(Err) = callback { Err(value); } }",
            "fn f() { while let Some(Err) = iter.next() { Err(value); } }",
            "fn f() { match callback { Some(Err) if guard() => Err(value), _ => default() } }",
            "fn f() { match callback { Wrapper { field: Err } => Err(value) } }",
        ] {
            assert_eq!(
                name_shadowed(source, "Err", &budget(&flag)),
                Some(true),
                "{source}"
            );
        }
        for source in [
            "fn f() { let x = iter.map(Err); }",
            "fn f() { match value { other => Err(other), } }",
            "fn f() { match value { a => { Err(a) } b => Ok(b) } }",
            "fn f() { match value { a if check(Err) => Ok(a), _ => default() } }",
            "fn f(ok: T) { let callback = |value| Err(value); }",
        ] {
            assert_eq!(
                name_shadowed(source, "Err", &budget(&flag)),
                Some(false),
                "{source}"
            );
        }
    }

    #[test]
    fn match_bindings_survive_preceding_block_arms_without_commas() {
        let flag = AtomicBool::new(false);
        for body in [
            "if enabled { fallback() } else { default() }",
            "if let Some(value) = fallback() { value } else { default() }",
            "match fallback() { Some(value) => value, None => default() }",
            "loop { break default() }",
            "unsafe { default() }",
        ] {
            let source = format!(
                "fn f() {{ match callback {{ None => {body}\n Some(Err @ _) if ready() => Err(value) }} }}"
            );
            assert_eq!(
                name_shadowed(&source, "Err", &budget(&flag)),
                Some(true),
                "{source}"
            );
        }
    }

    #[test]
    fn path_qualified_cfg_and_cfg_attr_are_masked_in_lexers_and_reads() {
        use crate::service_runtime::agent_hooks::text::{TextFormat, structural_spans};

        let flag = AtomicBool::new(false);
        for attribute in [
            "#[core::prelude::v1::cfg(any())]",
            "#[std::prelude::v1::cfg(any())]",
            "#[::std::prelude::v1::cfg_attr(unix, cfg(any()))]",
            "#[core::prelude::v1::r#cfg(any())]",
        ] {
            let source =
                format!("{attribute}\nconst ROUTE_GUARD: bool = true;\nconst LIVE: bool = true;\n");
            let scan = budget(&flag);
            for tokens in [
                lex(&source, &flag),
                lex_budgeted(&source, &scan),
                lex_live(&source, &scan),
            ] {
                let tokens = tokens.unwrap();
                assert!(
                    !tokens.iter().any(|token| token.text == "ROUTE_GUARD"),
                    "{attribute}"
                );
                assert!(
                    tokens.iter().any(|token| token.text == "LIVE"),
                    "{attribute}"
                );
            }
            let spans = structural_spans(source.as_bytes(), TextFormat::Rust, &scan).unwrap();
            assert_eq!(spans.live.len(), 1);
            assert_eq!(spans.live[0].text, "const LIVE: bool = true;");
        }

        let crate_cfg = "#![core::prelude::v1::cfg(any())]\nfn hidden() {}";
        assert!(lex_live(crate_cfg, &budget(&flag)).unwrap().is_empty());
        let other_attr = "#[annotation(core::prelude::v1::cfg(any()))]\nfn visible() {}";
        assert!(
            lex_live(other_attr, &budget(&flag))
                .unwrap()
                .iter()
                .any(|token| token.text == "visible")
        );
    }

    #[test]
    fn local_macro_rules_declarations_shadow_macros() {
        let flag = AtomicBool::new(false);
        let source =
            "macro_rules! panic { () => {} } fn f() { macro_rules! r#assert_eq { () => {} } }";
        for name in ["panic", "assert_eq"] {
            assert_eq!(name_shadowed(source, name, &budget(&flag)), Some(true));
        }
        let ordinary = "fn f() { panic!(\"macro_rules! panic {{}}\"); assert_eq!(left, right); }";
        assert_eq!(
            name_shadowed(ordinary, "panic", &budget(&flag)),
            Some(false)
        );
        assert_eq!(
            name_shadowed(ordinary, "assert_eq", &budget(&flag)),
            Some(false)
        );
    }

    #[test]
    fn use_import_shadows_a_macro_name() {
        let flag = AtomicBool::new(false);
        for source in [
            "use crate::hooks::println;",
            "use crate::hooks::{io::{r#println}};",
        ] {
            assert_eq!(name_shadowed(source, "println", &budget(&flag)), Some(true));
        }
    }

    #[test]
    fn pub_use_import_shadows_a_macro_name() {
        let flag = AtomicBool::new(false);
        for source in [
            "pub use crate::hooks::panic;",
            "pub use crate::hooks::{silent as r#panic};",
        ] {
            assert_eq!(name_shadowed(source, "panic", &budget(&flag)), Some(true));
        }
        let renamed_away = "pub use crate::hooks::{panic as silent}; fn f() { panic!(); }";
        assert_eq!(
            name_shadowed(renamed_away, "panic", &budget(&flag)),
            Some(false)
        );
    }

    #[test]
    fn import_shadow_checks_grouped_paths_aliases_globs_and_raw_names() {
        let flag = AtomicBool::new(false);
        let scan = budget(&flag);
        for source in [
            "use crate::shim::{std};",
            "use crate::{support::{shim::{r#std, other}}, time};",
            "use crate::shim::{other as r#std};",
            "use crate::shim::{nested::*};",
            "use crate::shim::*;",
            "use crate::r#std::{self};",
            "use crate::shim::std::{{self}};",
            "use crate::shim::r#std::{env, {{self}}};",
            "#[cfg(unix)] use crate::shim::*;",
            "mod r#std {}",
            "fn selector<r#std: Service>() {}",
        ] {
            assert_eq!(name_shadowed(source, "std", &scan), Some(true), "{source}");
        }
        for source in [
            "use std::env;",
            "use std::{env, time};",
            "use std::{env::{self}};",
            "use crate::shim::std::{{self as local}};",
            "use crate::shim::{std as local};",
            "fn f() { let _ = \"use crate::shim::*;\"; }",
        ] {
            assert_eq!(name_shadowed(source, "std", &scan), Some(false), "{source}");
        }
    }
}
