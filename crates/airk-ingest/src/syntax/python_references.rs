// SPDX-License-Identifier: Apache-2.0
//! Direct Python imports from a test's explicitly selected sibling src directory.
//! No inference of fixture types, receiver dispatch, re-exports or helper call chains.
use airk_core::agent_assist::VerifiedReference;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Parser, Tree};

fn parse(source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .ok()?;
    parser
        .parse(source, None)
        .filter(|t| !t.root_node().has_error())
}

fn children(n: Node<'_>) -> Vec<Node<'_>> {
    n.named_children(&mut n.walk()).collect()
}

fn text<'a>(n: Node<'_>, src: &'a str) -> &'a str {
    &src[n.byte_range()]
}

fn plain(s: &str) -> bool {
    let mut b = s.bytes();
    b.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn top_names<'s>(scope: Node<'_>, src: &'s str) -> BTreeMap<&'s str, usize> {
    let mut counts = BTreeMap::new();
    let mut pending = children(scope);
    while let Some(n) = pending.pop() {
        match n.kind() {
            "identifier" => *counts.entry(text(n, src)).or_default() += 1,
            "function_definition" | "class_definition" => {
                if let Some(name) = n.child_by_field_name("name") {
                    *counts.entry(text(name, src)).or_default() += 1;
                }
            }
            "wildcard_import" => {
                counts.insert("*", 1);
            }
            _ => pending.extend(children(n)),
        }
    }
    counts
}

pub struct Module {
    package: String,
    leaf: String,
    allow_package_import: bool,
    functions: BTreeMap<String, (usize, usize)>,
}

impl Module {
    /// A simple module inside an indexed, regular package. For "from package import module",
    /// refuse a package-level re-export or dynamic attribute of that name.
    pub fn new(
        package: &str,
        leaf: &str,
        initializer: &str,
        source: &str,
        symbols: &BTreeSet<String>,
    ) -> Option<Self> {
        if !plain(package) || !plain(leaf) || leaf == "__init__" {
            return None;
        }
        let init = parse(initializer)?;
        let exports = top_names(init.root_node(), initializer);
        let tree = parse(source)?;
        let root = tree.root_node();
        let names = top_names(root, source);
        if names.contains_key("*") {
            return None;
        }
        let mut functions = BTreeMap::new();
        for def in children(root)
            .into_iter()
            .filter(|n| n.kind() == "function_definition")
        {
            let name = text(def.child_by_field_name("name")?, source);
            if symbols.contains(name) && names.get(name) == Some(&1) {
                functions.insert(
                    name.to_owned(),
                    (def.start_position().row + 1, def.end_position().row + 1),
                );
            }
        }
        let allow_package_import = ![leaf, "__getattr__", "*"]
            .iter()
            .any(|n| exports.contains_key(n));
        (!functions.is_empty()).then(|| Self {
            package: package.into(),
            leaf: leaf.into(),
            allow_package_import,
            functions,
        })
    }

    pub fn references(&self, source: &str, tests: &[String]) -> Vec<VerifiedReference> {
        let Some(tree) = parse(source) else {
            return Vec::new();
        };
        let root = tree.root_node();
        let top = children(root);
        let names = top_names(root, source);
        if names.contains_key("*") {
            return Vec::new();
        }
        let mut sys = false;
        let mut path = false;
        let mut bound_root = false;
        let mut bindings = BTreeMap::new();
        let mut examined = 0;
        let mut out = Vec::new();
        for stmt in top {
            let s = text(stmt, source);
            if stmt.kind() == "import_statement" && s == "import sys" {
                sys = true;
            }
            if stmt.kind() == "import_from_statement" && s == "from pathlib import Path" {
                path = true;
            }
            if stmt.kind() == "expression_statement" && s.contains("sys.path") {
                let expected =
                    r#"sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))"#;
                if !sys || !path || (s != expected && s != expected.replace('"', "'")) {
                    return Vec::new();
                }
                bound_root = true;
            }
            if !bound_root {
                continue;
            }
            if stmt.kind() == "import_from_statement" {
                let Some(origin) = stmt.child_by_field_name("module_name") else {
                    continue;
                };
                let origin = text(origin, source);
                for item in stmt.children_by_field_name("name", &mut stmt.walk()) {
                    let original = text(item.child_by_field_name("name").unwrap_or(item), source);
                    let alias = item.child_by_field_name("alias").unwrap_or(item);
                    let name = text(alias, source);
                    if !plain(name) {
                        continue;
                    }
                    let function = if origin == format!("{}.{}", self.package, self.leaf)
                        && self.functions.contains_key(original)
                    {
                        Some(original)
                    } else if self.allow_package_import
                        && origin == self.package
                        && original == self.leaf
                    {
                        None
                    } else {
                        continue;
                    };
                    examined += 1;
                    if examined > 32 {
                        return Vec::new();
                    }
                    if unambiguous_binding(root, alias, name, source) {
                        bindings.insert(name, function);
                    }
                }
            }
            if stmt.kind() != "function_definition" {
                continue;
            }
            let Some(name) = stmt.child_by_field_name("name").map(|n| text(n, source)) else {
                continue;
            };
            if !name.starts_with("test_")
                || names.get(name) != Some(&1)
                || !tests.iter().any(|t| t == name)
            {
                continue;
            }
            let Some(body) = stmt.child_by_field_name("body") else {
                continue;
            };
            let mut pending = vec![body];
            while let Some(node) = pending.pop() {
                if matches!(
                    node.kind(),
                    "function_definition" | "class_definition" | "lambda"
                ) {
                    continue;
                }
                pending.extend(children(node).into_iter().rev());
                if node.kind() != "call" {
                    continue;
                }
                let Some(f) = node.child_by_field_name("function") else {
                    continue;
                };
                let target = match f.kind() {
                    "identifier" => bindings.get(text(f, source)).copied().flatten(),
                    "attribute" => {
                        let (Some(obj), Some(attr)) = (
                            f.child_by_field_name("object"),
                            f.child_by_field_name("attribute"),
                        ) else {
                            continue;
                        };
                        (obj.kind() == "identifier"
                            && bindings.get(text(obj, source)) == Some(&None))
                        .then(|| text(attr, source))
                    }
                    _ => None,
                };
                let Some((sym, (start, end))) =
                    target.and_then(|t| self.functions.get_key_value(t))
                else {
                    continue;
                };
                let r = VerifiedReference {
                    test: name.into(),
                    symbol: sym.clone(),
                    line: f.end_position().row + 1,
                    source_start: *start,
                    source_end: *end,
                };
                if !out.contains(&r) {
                    out.push(r);
                }
                if out.len() == 32 {
                    return out;
                }
            }
        }
        out
    }
}

// An identifier can be rebound anywhere in a Python function, including after a call.
// Admit only this import and ordinary direct calls or qualified calls through its binding.
fn unambiguous_binding(root: Node<'_>, import: Node<'_>, name: &str, source: &str) -> bool {
    let mut pending = vec![root];
    while let Some(n) = pending.pop() {
        if n == import {
            continue;
        }
        pending.extend(children(n));
        if n.kind() != "identifier" || text(n, source) != name {
            continue;
        }
        let Some(p) = n.parent() else { return false };
        if p.kind() == "attribute" && p.child_by_field_name("attribute") == Some(n) {
            continue;
        }
        if p.kind() == "call" && p.child_by_field_name("function") == Some(n) {
            continue;
        }
        if p.kind() == "attribute"
            && p.child_by_field_name("object") == Some(n)
            && p.parent().is_some_and(|call| {
                call.kind() == "call" && call.child_by_field_name("function") == Some(p)
            })
        {
            continue;
        }
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    const PRE: &str = "import sys\nfrom pathlib import Path\nsys.path.insert(0, str(Path(__file__).resolve().parent.parent / \"src\"))\n";
    #[test]
    fn pytest_direct_package_imports_identify_the_source_function_and_call_line() {
        let names = ["send".to_owned()].into_iter().collect();
        let m = Module::new(
            "wire",
            "api",
            "",
            "def send(data):\n    return data\n",
            &names,
        )
        .unwrap();
        let test = format!(
            "{PRE}from wire import api as commands\nfrom wire.api import send as transmit\n\ndef test_sends():\n    commands.send(1)\n    transmit(2)\n"
        );
        let tests = ["test_sends".to_owned()];
        let rows = m.references(&test, &tests);
        assert_eq!(
            rows.iter()
                .map(|r| (
                    r.test.as_str(),
                    r.symbol.as_str(),
                    r.line,
                    r.source_start,
                    r.source_end
                ))
                .collect::<Vec<_>>(),
            [
                ("test_sends", "send", 8, 1, 2),
                ("test_sends", "send", 9, 1, 2)
            ]
        );
        assert!(
            m.references(&test.replace("from wire", "from other"), &tests)
                .is_empty()
        );
        assert!(m.references(&test.replace(PRE, ""), &tests).is_empty());
        assert!(
            m.references(
                &test.replace("def test_sends():", "def test_sends(commands, transmit):"),
                &tests
            )
            .is_empty()
        );
        let shadow = Module::new(
            "wire",
            "api",
            "api = something\n",
            "def send(data):\n    return data\n",
            &names,
        )
        .unwrap();
        assert_eq!(shadow.references(&test, &tests).len(), 1);
    }
}
