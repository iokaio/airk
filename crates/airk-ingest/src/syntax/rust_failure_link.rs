// SPDX-License-Identifier: Apache-2.0
//! Proof for direct crate-qualified calls in ordinary Rust library tests.

use tree_sitter::{Node, Parser, Tree};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub test: String,
    pub test_line: u32,
    pub symbol: String,
    pub reference_line: u32,
    pub symbol_first: u32,
    pub symbol_last: u32,
}

fn parse(source: &str) -> Option<Tree> {
    if source.len() > 128 * 1024 {
        return None;
    }
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .ok()?;
    parser
        .parse(source, None)
        .filter(|tree| !tree.root_node().has_error())
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

fn name<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    let name = text(node.child_by_field_name("name")?, source);
    let mut bytes = name.bytes();
    (bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    .then_some(name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Marker {
    Plain,
    Test,
    TestModule,
}

/// Scan the whole namespace. Expansion, imports and unqualified attributes
/// can change which declarations exist or which attribute a test invokes.
fn namespace<'a>(node: Node<'a>, source: &str) -> Option<Vec<(Node<'a>, Marker)>> {
    let mut items = Vec::new();
    let mut marker = Marker::Plain;
    for item in children(node) {
        match item.kind() {
            "line_comment" | "block_comment" => continue,
            "attribute_item" if marker == Marker::Plain => {
                marker = match text(item, source) {
                    "#[test]" => Marker::Test,
                    "#[cfg(test)]" => Marker::TestModule,
                    _ => return None,
                };
                continue;
            }
            "mod_item" if marker != Marker::Test => {}
            "function_item" if marker != Marker::TestModule => {}
            _ => return None,
        }
        items.push((item, marker));
        marker = Marker::Plain;
    }
    (marker == Marker::Plain).then_some(items)
}

fn unique<'a>(
    items: &[(Node<'a>, Marker)],
    identifier: &str,
    source: &str,
) -> Option<(Node<'a>, Marker)> {
    let mut matches = items
        .iter()
        .copied()
        .filter(|(item, _)| name(*item, source) == Some(identifier));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn line(row: usize) -> Option<u32> {
    u32::try_from(row.checked_add(1)?).ok()
}

fn reference(node: Node<'_>, source: &str, path: &str) -> Option<u32> {
    let mut pending = vec![node];
    let mut found = None;
    while let Some(node) = pending.pop() {
        match node.kind() {
            // A body attribute can make its statement or expression disappear.
            // Refuse the inspected body when its expanded form is unknown.
            "attribute_item" | "inner_attribute_item" => return None,
            "block" | "let_declaration" | "expression_statement" | "arguments" => {}
            "call_expression" => {
                let function = node.child_by_field_name("function")?;
                if found.is_none()
                    && function.kind() == "scoped_identifier"
                    && text(function, source) == path
                {
                    found = Some(line(function.start_position().row)?);
                }
            }
            _ => continue,
        }
        // Search in source order. Macro token trees and nested items never count.
        pending.extend(children(node).into_iter().rev());
    }
    found
}

/// Find the exact libtest name in the selected library's module namespace and
/// prove one direct call to a free function in that library. External module
/// text is provided only for conventional, uniquely pinned sibling .rs files.
pub fn prove(
    root: &str,
    source_module: Option<(&str, &str)>,
    test_module: Option<(&str, &str)>,
    test_name: &str,
    symbol: &str,
) -> Option<Link> {
    let parsed_root = parse(root)?;
    let root_items = namespace(parsed_root.root_node(), root)?;
    let parse_external = |(module, text)| {
        let (declaration, _) = unique(&root_items, module, root)?;
        if declaration.kind() != "mod_item" || declaration.child_by_field_name("body").is_some() {
            return None;
        }
        parse(text)
    };
    let source_tree = source_module.map(parse_external).unwrap_or(None);
    let (source_items, source, path) = if let Some((module, source)) = source_module {
        (
            namespace(source_tree.as_ref()?.root_node(), source)?,
            source,
            format!("crate::{module}::{symbol}"),
        )
    } else {
        (root_items.clone(), root, format!("crate::{symbol}"))
    };
    let (definition, Marker::Plain) = unique(&source_items, symbol, source)? else {
        return None;
    };
    if definition.kind() != "function_item" {
        return None;
    }

    let test_tree = test_module.map(parse_external).unwrap_or(None);
    let mut parts: Vec<_> = test_name.split("::").collect();
    let test = parts.pop()?;
    if parts.len() > 8 {
        return None;
    }
    let (mut items, test_source) = if let Some((module, source)) = test_module {
        if parts.first() != Some(&module) {
            return None;
        }
        parts.remove(0);
        (namespace(test_tree.as_ref()?.root_node(), source)?, source)
    } else {
        (root_items, root)
    };
    for module in parts {
        let (declaration, _) = unique(&items, module, test_source)?;
        if declaration.kind() != "mod_item" {
            return None;
        }
        items = namespace(declaration.child_by_field_name("body")?, test_source)?;
    }
    let (test, Marker::Test) = unique(&items, test, test_source)? else {
        return None;
    };
    let body = test.child_by_field_name("body")?;
    Some(Link {
        test: test_name.to_owned(),
        test_line: line(test.start_position().row)?,
        symbol: symbol.to_owned(),
        reference_line: reference(body, test_source, &path)?,
        symbol_first: line(definition.start_position().row)?,
        symbol_last: line(definition.end_position().row)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "#[cfg(test)]\nmod checks;\nmod worker;\nfn step() {}\n";
    const TEST: &str = "#[test]\nfn fails() {\n    let _ = crate::worker::step();\n}\n";
    const SOURCE: &str = "pub(crate) fn step() {\n    let _ = 1;\n}\n";

    #[test]
    fn rust_failure_link_requires_exact_target_module_test_and_function() {
        let link = prove(
            ROOT,
            Some(("worker", SOURCE)),
            Some(("checks", TEST)),
            "checks::fails",
            "step",
        )
        .unwrap();
        assert_eq!(
            (
                link.test_line,
                link.reference_line,
                link.symbol_first,
                link.symbol_last
            ),
            (2, 3, 1, 3)
        );
        assert!(
            prove(
                ROOT,
                Some(("worker", SOURCE)),
                Some(("checks", TEST)),
                "other::fails",
                "step"
            )
            .is_none()
        );
        assert!(prove(ROOT, None, Some(("checks", TEST)), "checks::fails", "step").is_none());
    }

    #[test]
    fn rust_failure_link_refuses_ambiguity_aliases_and_token_matches() {
        let run = |root, source, test| {
            prove(
                root,
                Some(("worker", source)),
                Some(("checks", test)),
                "checks::fails",
                "step",
            )
        };
        assert!(run(ROOT, "fn step() {}\nfn step(x: u32) {}", TEST).is_none());
        assert!(run("mod worker;\nmod checks;\nmod checks {}", SOURCE, TEST).is_none());
        assert!(
            run(
                ROOT,
                SOURCE,
                "#[test]\nfn fails() { let _ = \"crate::worker::step()\"; }"
            )
            .is_none()
        );
        assert!(
            run(
                ROOT,
                SOURCE,
                "#[test]\nfn fails() { anything!(crate::worker::step()); }"
            )
            .is_none()
        );
        assert!(
            run(
                ROOT,
                SOURCE,
                "use crate::worker::step;\n#[test]\nfn fails() { step(); }"
            )
            .is_none()
        );
        assert!(
            run(
                ROOT,
                SOURCE,
                "#[test]\nfn fails() { fn nested() { crate::worker::step(); } }"
            )
            .is_none()
        );
        assert!(
            run(
                ROOT,
                SOURCE,
                "#[other::test]\nfn fails() { crate::worker::step(); }"
            )
            .is_none()
        );
    }

    #[test]
    fn rust_failure_link_walks_the_full_inline_test_name() {
        let root =
            "fn step() {}\n#[cfg(test)]\nmod checks { #[test] fn fails() { crate::step(); } }";
        assert!(prove(root, None, None, "checks::fails", "step").is_some());
        assert!(prove(root, None, None, "fails", "step").is_none());
    }

    #[test]
    fn rust_failure_link_checks_compiled_body_and_visits_arguments() {
        // The review fixture's five libtest functions all fail. The compiled
        // bodies of direct, binding and block contain no call to step.
        let root = r#"// SPDX-License-Identifier: Apache-2.0

pub fn step(_arg: bool) {}

#[test]
fn direct() {
    #[cfg(any())]
    crate::step();
    panic!("fixture failure");
}

#[test]
fn binding() {
    #[cfg_attr(all(), cfg(any()))]
    let _value = crate::step();
    panic!("fixture failure");
}

#[test]
fn block() {
    #[cfg(any())]
    {
        crate::step();
    }
    panic!("fixture failure");
}

#[test]
fn control() {
    crate::step(true);
    panic!("fixture failure");
}

fn consume(_: ()) {}

#[test]
fn argument() {
    consume(crate::step(true));
    panic!("fixture failure");
}
"#;
        for (test, expected) in [
            ("direct", None),
            ("binding", None),
            ("block", None),
            ("control", Some(30)),
            ("argument", Some(38)),
        ] {
            assert_eq!(
                prove(root, None, None, test, "step").map(|link| link.reference_line),
                expected,
                "{test}"
            );
        }
    }
}
