// SPDX-License-Identifier: Apache-2.0
//! Derive exact VSTest method selectors from indexed C# declaration syntax.
use std::collections::BTreeMap;
use tree_sitter::{Node, Parser};

/// Unambiguous xUnit methods among the requested short names in one test file.
/// Unknown attribute aliases, nested or generic test classes and incomplete syntax
/// cannot establish the runner's fully-qualified name.
pub fn xunit_method_selectors(source: &str, names: &[String]) -> BTreeMap<String, String> {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_c_sharp::LANGUAGE.into())
        .is_err()
    {
        return BTreeMap::new();
    }
    let Some(tree) = parser.parse(source, None) else {
        return BTreeMap::new();
    };
    let root = tree.root_node();
    if root.has_error() {
        return BTreeMap::new();
    }
    let mut cursor = root.walk();
    let file_namespace = root
        .named_children(&mut cursor)
        .find(|node| node.kind() == "file_scoped_namespace_declaration");
    let mut matches = BTreeMap::new();
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        if node.kind() == "method_declaration" {
            let Some(name) = field_name(node, source) else {
                continue;
            };
            if names.iter().any(|wanted| wanted.eq_ignore_ascii_case(name)) {
                matches
                    .entry(name.to_ascii_lowercase())
                    .and_modify(|value| *value = None)
                    .or_insert_with(|| {
                        selector(node, name, source, file_namespace).map(|fq| (name.to_owned(), fq))
                    });
            }
        } else {
            let mut walk = node.walk();
            nodes.extend(node.named_children(&mut walk));
        }
    }
    matches.into_values().flatten().collect()
}

pub(super) fn field_name<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    node.child_by_field_name("name")?
        .utf8_text(source.as_bytes())
        .ok()
}

pub(super) fn plain_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub(super) fn has_modifier(node: Node<'_>, source: &str, modifier: &str) -> bool {
    let mut walk = node.walk();
    node.named_children(&mut walk).any(|child| {
        child.kind() == "modifier" && child.utf8_text(source.as_bytes()).ok() == Some(modifier)
    })
}

pub(super) fn selector(
    method: Node<'_>,
    name: &str,
    source: &str,
    file_namespace: Option<Node<'_>>,
) -> Option<String> {
    let mut walk = method.walk();
    let recognized = method
        .named_children(&mut walk)
        .filter(|child| child.kind() == "attribute_list")
        .any(|list| {
            let mut walk = list.walk();
            list.named_children(&mut walk).any(|attr| {
                attr.kind() == "attribute"
                    && matches!(
                        field_name(attr, source),
                        Some(
                            "Fact"
                                | "FactAttribute"
                                | "Xunit.Fact"
                                | "Xunit.FactAttribute"
                                | "Theory"
                                | "TheoryAttribute"
                                | "Xunit.Theory"
                                | "Xunit.TheoryAttribute"
                        )
                    )
            })
        });
    if !recognized
        || !plain_name(name)
        || !has_modifier(method, source, "public")
        || method.child_by_field_name("type_parameters").is_some()
    {
        return None;
    }
    let class = method.parent()?.parent()?;
    let mut walk = class.walk();
    if class.kind() != "class_declaration"
        || !has_modifier(class, source, "public")
        || has_modifier(class, source, "abstract")
        || class
            .named_children(&mut walk)
            .any(|n| n.kind() == "type_parameter_list")
    {
        return None;
    }
    let class_name = field_name(class, source)?;
    if !plain_name(class_name) {
        return None;
    }
    let mut parts = vec![name, class_name];
    let mut owner = class.parent()?;
    while owner.kind() == "declaration_list" {
        let ns = owner.parent()?;
        if ns.kind() != "namespace_declaration" {
            return None;
        }
        parts.push(field_name(ns, source)?);
        owner = ns.parent()?;
    }
    if owner.kind() != "compilation_unit" {
        return None;
    }
    if let Some(ns) = file_namespace {
        parts.push(field_name(ns, source)?);
    }
    if !parts.iter().all(|part| part.split('.').all(plain_name)) {
        return None;
    }
    parts.reverse();
    Some(parts.join("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_qualified_method_requires_an_unambiguous_xunit_declaration() {
        let source = r#"namespace Sample.Tests {
            public class MainTests {
                [Fact] public void Works() {}
                [Fact] public void WorksMore() {}
                public void Helper() {}
                [Fact] public void Shared() {}
            }
            public class OtherTests { [Fact] public void Shared() {} }
        }"#;
        let names = ["Works", "Shared", "Helper"].map(str::to_owned);
        assert_eq!(
            xunit_method_selectors(source, &names),
            BTreeMap::from([("Works".into(), "Sample.Tests.MainTests.Works".into())])
        );
    }
}
