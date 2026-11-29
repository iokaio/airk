// SPDX-License-Identifier: Apache-2.0
//! Conservative source evidence for an xUnit test directly invoking an indexed static C# method.
use super::xunit::{field_name, has_modifier, plain_name, selector};
use airk_core::agent_assist::VerifiedReference;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

#[derive(PartialEq, Eq)]
pub struct SourceMember {
    pub class: String,
    namespace: String,
    pub name: String,
    start: usize,
    end: usize,
}

fn walk<'tree>(root: Node<'tree>, mut visit: impl FnMut(Node<'tree>)) {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        visit(node);
        let mut cursor = node.walk();
        pending.extend(node.named_children(&mut cursor));
    }
}

fn file_namespace(root: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .find(|child| child.kind() == "file_scoped_namespace_declaration")
}

fn namespace(class: Node<'_>, source: &str) -> Option<String> {
    let mut parts = Vec::new();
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
    if let Some(ns) = file_namespace(owner) {
        parts.push(field_name(ns, source)?);
    }
    parts.reverse();
    parts
        .iter()
        .all(|s| s.split('.').all(plain_name))
        .then(|| parts.join("."))
}

/// Exclude overloads, generic or nested classes, partial declarations and instance members.
/// A short method name alone never identifies its declaration.
pub fn static_members(source: &str) -> Vec<SourceMember> {
    super::csharp_proof::prove(source, members_in)
}

fn members_in(source: &str, root: Node<'_>) -> Vec<SourceMember> {
    let mut methods = BTreeMap::new();
    walk(root, |method| {
        if method.kind() != "method_declaration" {
            return;
        }
        let Some(class) = method.parent().and_then(|body| body.parent()) else {
            return;
        };
        if class.kind() != "class_declaration" {
            return;
        }
        let (Some(name), Some(kind), Some(ns)) = (
            field_name(method, source),
            field_name(class, source),
            namespace(class, source),
        ) else {
            return;
        };
        let mut cursor = class.walk();
        let supported = plain_name(name)
            && plain_name(kind)
            && !has_modifier(class, source, "partial")
            && !class
                .named_children(&mut cursor)
                .any(|n| n.kind() == "type_parameter_list")
            && has_modifier(method, source, "static");
        let member = supported.then(|| SourceMember {
            class: kind.to_owned(),
            namespace: ns.clone(),
            name: name.to_owned(),
            start: method.start_position().row + 1,
            end: method.end_position().row + 1,
        });
        methods
            .entry((ns, kind.to_owned(), name.to_owned()))
            .and_modify(|value| *value = None)
            .or_insert(member);
    });
    methods.into_values().flatten().collect()
}

fn enclosing_test<'a>(call: Node<'a>, source: &str, root: Node<'a>) -> Option<(String, String)> {
    let mut owner = call.parent()?;
    while owner.kind() != "method_declaration" {
        if matches!(
            owner.kind(),
            "local_function_statement" | "anonymous_method_expression" | "lambda_expression"
        ) {
            return None;
        }
        owner = owner.parent()?;
    }
    let test = field_name(owner, source)?;
    selector(owner, test, source, file_namespace(root))?;
    let fixture = owner.parent()?.parent()?;
    let mut cursor = fixture.walk();
    if has_modifier(fixture, source, "partial")
        || fixture
            .named_children(&mut cursor)
            .any(|n| n.kind() == "base_list")
    {
        return None;
    }
    let ns = namespace(fixture, source)?;
    Some((test.to_owned(), ns))
}

/// Admit a simple Class.Member(...) invocation in an attributed test. Reject receiver names
/// that also occur as declared values or type aliases in this file.
pub fn verified_calls(
    source: &str,
    members: &[SourceMember],
    tests: &[String],
) -> Vec<VerifiedReference> {
    super::csharp_proof::prove(source, |source, root| {
        calls_in(source, root, members, tests)
    })
}

fn calls_in(
    source: &str,
    root: Node<'_>,
    members: &[SourceMember],
    tests: &[String],
) -> Vec<VerifiedReference> {
    let receiver_names: BTreeSet<&str> =
        members.iter().map(|member| member.class.as_str()).collect();
    let mut imports = BTreeSet::new();
    let mut shadowed = BTreeSet::new();
    let mut calls = Vec::new();
    walk(root, |node| {
        if node.kind() == "using_directive" {
            let text = node.utf8_text(source.as_bytes()).unwrap_or_default();
            if let Some(rest) = text.trim().strip_prefix("using ") {
                let path = rest.trim_end_matches(';').trim();
                if let Some((alias, _)) = path.split_once('=') {
                    shadowed.insert(alias.trim().to_owned());
                } else if node.parent() == Some(root) && path.split('.').all(plain_name) {
                    imports.insert(path.to_owned());
                }
            }
        } else if node.kind() == "identifier" {
            // A differently used receiver spelling could declare a value, type parameter, alias,
            // or another type. Only accept a file using that name exclusively as a qualifier.
            let qualifier = node.parent().is_some_and(|p| {
                p.kind() == "member_access_expression"
                    && p.child_by_field_name("expression") == Some(node)
            });
            if !qualifier
                && let Ok(word) = node.utf8_text(source.as_bytes())
                && receiver_names.contains(word)
            {
                shadowed.insert(word.to_owned());
            }
        } else if node.kind() == "invocation_expression" {
            calls.push(node);
        }
    });
    calls.sort_by_key(Node::start_byte);
    let mut result = Vec::new();
    for call in calls {
        let Some(access) = call.child_by_field_name("function") else {
            continue;
        };
        if access.kind() != "member_access_expression" {
            continue;
        }
        let Some(receiver) = access.child_by_field_name("expression") else {
            continue;
        };
        if receiver.kind() != "identifier" {
            continue;
        }
        let Ok(class) = receiver.utf8_text(source.as_bytes()) else {
            continue;
        };
        if shadowed.contains(class) {
            continue;
        }
        let Some(name) = field_name(access, source) else {
            continue;
        };
        let Some((test, namespace)) = enclosing_test(call, source, root) else {
            continue;
        };
        if !tests.contains(&test) {
            continue;
        }
        let mut matched = members.iter().filter(|m| {
            m.name == name
                && m.class == class
                && (m.namespace == namespace || imports.contains(&m.namespace))
        });
        let Some(member) = matched.next() else {
            continue;
        };
        if matched.next().is_some() {
            continue;
        }
        let evidence = VerifiedReference {
            test,
            symbol: name.to_owned(),
            line: access.end_position().row + 1,
            source_start: member.start,
            source_end: member.end,
        };
        if !result.contains(&evidence) {
            result.push(evidence);
        }
        if result.len() == 32 {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{static_members, verified_calls};

    #[test]
    fn xunit_direct_static_call_targets_only_its_unique_source_member() {
        let source = "namespace Prod;\npublic class Sender {\n public static int Open() => 1;\n public void Dispose() {}\n}";
        let test = "using Prod;\nusing Xunit;\nnamespace Tests;\npublic class Suite {\n [Fact] public void Connects() { Sender.Open(); }\n public void Helper() { Sender.Open(); }\n [Fact] public void Cleanup() { process.Dispose(); }\n}";
        let names = ["Connects".into(), "Helper".into(), "Cleanup".into()];
        let members = static_members(source);
        let found = verified_calls(test, &members, &names);
        assert_eq!(found.len(), 1);
        let r = &found[0];
        assert_eq!(
            (&*r.test, &*r.symbol, r.line, r.source_start, r.source_end),
            ("Connects", "Open", 5, 3, 3)
        );
        for foreign in [
            test.replace("using Prod;", "using Other;"),
            test.replace("Sender.Open();", "var Sender = other; Sender.Open();"),
        ] {
            assert!(verified_calls(&foreign, &members, &names).is_empty());
        }
        let overloaded =
            source.replace("public void Dispose()", "public static void Open(int port)");
        assert!(verified_calls(test, &static_members(&overloaded), &names).is_empty());
    }
    #[test]
    fn conditional_property_recovery_preserves_only_independently_proven_test_calls() {
        use crate::syntax::xunit_method_selectors;
        let production = "namespace App; public class Relay { public static void Open() {} }";
        let methods = static_members(production);
        let test = r#"using App;
using Xunit;
namespace Checks;
public class Suite {
    private static string Configuration =>
#if DEBUG
        "Debug";
#else
        "Release";
#endif
    [Fact] public void Reconnects() {
        Relay.Open();
    }
}"#;
        let names = ["Reconnects".to_owned()];
        let calls = verified_calls(test, &methods, &names);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].line, 12);
        assert_eq!(calls[0].symbol, "Open");
        assert_eq!(
            xunit_method_selectors(test, &names)["Reconnects"],
            "Checks.Suite.Reconnects"
        );

        for broken in [
            test.replace("\"Release\";", "1 + ;"),
            test.replace("Relay.Open();", "Relay.Open( ;"),
            test.replace("#if DEBUG", "#if DEBUG &&"),
        ] {
            assert!(verified_calls(&broken, &methods, &names).is_empty());
            assert!(xunit_method_selectors(&broken, &names).is_empty());
        }
        for unsafe_receiver in [
            test.replace("using App;", "using App;\nusing Relay = Other.Relay;"),
            test.replace("Relay.Open();", "var Relay = alien; Relay.Open();"),
            test.replace("using App;", "using Other;"),
        ] {
            assert!(verified_calls(&unsafe_receiver, &methods, &names).is_empty());
        }
        let overload = production.replace(
            "void Open() {}",
            "void Open() {} public static void Open(int n) {}",
        );
        assert!(verified_calls(test, &static_members(&overload), &names).is_empty());
    }
}
