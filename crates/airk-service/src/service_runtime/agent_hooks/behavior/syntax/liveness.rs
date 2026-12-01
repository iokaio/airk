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

/// Return disjoint token ranges. Losing a conditional statement can change the
/// meaning of the surviving statements in its body, so the smallest supported
/// exclusion is a complete file-level item. Keep ambiguous adjacent units together.
pub(super) fn ranges(
    tokens: &[Token<'_>],
    cancel: &AtomicBool,
    scan: Option<&ScanBudget<'_>>,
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
                && (at(tokens, bracket + 1, "cfg") || at(tokens, bracket + 1, "cfg_attr"))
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
        if token.kind != Kind::Word || token.text != name || i == 0 {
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
        let mut import_self = import && at(&tokens, i + 1, "::") && at(&tokens, i + 2, "self");
        if import && at(&tokens, i + 1, "::") && at(&tokens, i + 2, "{") {
            let group = i + 2;
            for child in scan.iter(group + 1..tokens[group].close) {
                let child = child.ok()?;
                if tokens[child].parent == Some(group)
                    && at(&tokens, child, "self")
                    && matches!(tokens[child - 1].text, "{" | ",")
                    && !at(&tokens, child + 1, "as")
                {
                    import_self = true;
                    break;
                }
            }
        }
        let parameter = previous.kind == Kind::Punct
            && matches!(previous.text, "<" | ",")
            && (at(&tokens, i + 1, ":")
                || at(&tokens, i + 1, ">")
                || at(&tokens, i + 1, "=")
                || at(&tokens, i + 1, ","));
        if declares_name || import_leaf || import_self || parameter {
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
            "#[cfg(unix)] use crate::shim::*;",
            "mod r#std {}",
            "fn selector<r#std: Service>() {}",
        ] {
            assert_eq!(name_shadowed(source, "std", &scan), Some(true), "{source}");
        }
        for source in [
            "use std::env;",
            "use std::{env, time};",
            "use crate::shim::{std as local};",
            "fn f() { let _ = \"use crate::shim::*;\"; }",
        ] {
            assert_eq!(name_shadowed(source, "std", &scan), Some(false), "{source}");
        }
    }
}
