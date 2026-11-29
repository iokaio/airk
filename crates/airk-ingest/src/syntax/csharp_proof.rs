// SPDX-License-Identifier: Apache-2.0
//! Recover a conditional expression-bodied property only if both complete C# parses prove
//! the same result. Byte and line offsets remain those of the actual indexed source.
use std::ops::Range;
use tree_sitter::{Node, Parser};

pub(super) fn prove<T: Default + PartialEq>(
    source: &str,
    evidence: impl Fn(&str, Node<'_>) -> T,
) -> T {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_c_sharp::LANGUAGE.into())
        .is_err()
    {
        return T::default();
    }
    let Some(original) = parser.parse(source, None) else {
        return T::default();
    };
    if !original.root_node().has_error() {
        return evidence(source, original.root_node());
    }

    let Some([start, otherwise, end]) = conditional_property(original.root_node(), source) else {
        return T::default();
    };
    let mut first = source.as_bytes().to_vec();
    let mut second = first.clone();
    blank(&mut first[start.clone()]);
    blank(&mut first[otherwise.start..end.end]);
    blank(&mut second[start.start..otherwise.end]);
    blank(&mut second[end]);
    let result = |parser: &mut Parser, text: &[u8]| {
        let text = std::str::from_utf8(text).ok()?;
        let tree = parser.parse(text, None)?;
        (!tree.root_node().has_error()).then(|| evidence(text, tree.root_node()))
    };
    match (result(&mut parser, &first), result(&mut parser, &second)) {
        (Some(a), Some(b)) if a == b => a,
        _ => T::default(),
    }
}

fn blank(bytes: &mut [u8]) {
    for byte in bytes {
        if !matches!(*byte, b'\r' | b'\n') {
            *byte = b' ';
        }
    }
}

fn conditional_in_property(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    // With an attribute immediately after #endif the defective parse can attach
    // [Fact] as a subscript on the conditional. Only the two clean parses prove it.
    let arrow = if parent.kind() == "element_access_expression"
        && parent.child_by_field_name("expression") == Some(node)
    {
        parent.parent()
    } else {
        Some(parent)
    };
    arrow.is_some_and(|p| {
        p.kind() == "arrow_expression_clause"
            && p.parent()
                .is_some_and(|member| member.kind() == "property_declaration")
    })
}

fn conditional_property(root: Node<'_>, source: &str) -> Option<[Range<usize>; 3]> {
    let mut stack = vec![root];
    let mut conditional = None;
    while let Some(n) = stack.pop() {
        if !n.has_error() {
            continue;
        }
        if n.kind() == "preproc_if"
            && conditional_in_property(n)
            && conditional.replace(n).is_some()
        {
            return None;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    let n = conditional?;
    let mut tokens = Vec::new();
    let mut stack = vec![n];
    while let Some(child) = stack.pop() {
        if child.kind().starts_with('#') {
            let lo = source[..child.start_byte()]
                .rfind('\n')
                .map_or(0, |p| p + 1);
            let hi = source[child.end_byte()..]
                .find('\n')
                .map_or(source.len(), |p| child.end_byte() + p + 1);
            tokens.push((child.kind(), lo..hi));
        } else {
            let mut cursor = child.walk();
            stack.extend(child.children(&mut cursor));
        }
    }
    tokens.sort_by_key(|(_, line)| line.start);
    let [(first, a), (middle, b), (last, c)] = tokens.as_slice() else {
        return None;
    };
    if (*first, *middle, *last) != ("#if", "#else", "#endif") || a.end > b.start || b.end > c.start
    {
        return None;
    }
    let mut condition = source[a.clone()].split_whitespace();
    if condition.next() != Some("#if")
        || !condition.next().is_some_and(super::xunit::plain_name)
        || condition.next().is_some()
        || source[b.clone()].trim() != "#else"
        || source[c.clone()].trim() != "#endif"
    {
        return None;
    }
    Some([a.clone(), b.clone(), c.clone()])
}
