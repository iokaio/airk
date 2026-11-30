// SPDX-License-Identifier: Apache-2.0
//! Read the documented declaration from a bounded Rust token stream.

use super::super::behavior::syntax::{Kind, Token, lex};
use airk_core::agent_assist::secret_marker;
use std::{collections::BTreeSet, sync::atomic::AtomicBool};

#[derive(Default)]
struct Attributes<'a> {
    default: Option<(Option<&'a str>, u32)>,
    skip_if: Option<(&'a str, u32)>,
    rename: Option<(&'a str, u32)>,
    rename_all: Option<&'a str>,
    deny_unknown: Option<u32>,
    other: Option<u32>,
    tag: bool,
    default_variant: bool,
    derive_default: bool,
    deserialize: bool,
    custom: bool,
}

struct Item<'a> {
    name: &'a str,
    name_at: usize,
    body: usize,
    attributes: Attributes<'a>,
}

struct Field<'a> {
    name: &'a str,
    line: u32,
    ty: &'a [Token<'a>],
    attributes: Attributes<'a>,
}

pub(super) struct Evidence {
    pub(super) owner: String,
    pub(super) field: String,
    pub(super) rust_type: String,
    pub(super) line: u32,
    pub(super) notes: Vec<(u32, String)>,
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.as_bytes()[0].is_ascii_alphabetic()
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !secret_marker(text)
}

fn split_items<'a>(tokens: &[Token<'a>], start: usize, end: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let (mut first, mut i, mut angles) = (start, start, 0usize);
    while i < end {
        let token = tokens[i];
        if token.close > i {
            i = token.close + 1;
            continue;
        }
        match token.text {
            "<" => angles += 1,
            ">" => angles = angles.saturating_sub(1),
            "," if angles == 0 => {
                spans.push((first, i));
                first = i + 1;
            }
            _ => (),
        }
        i += 1;
    }
    if first < end {
        spans.push((first, end));
    }
    spans
}

fn read_attributes<'a>(tokens: &[Token<'a>], start: usize, end: usize, attrs: &mut Attributes<'a>) {
    if matches!(tokens.get(start..end), Some([attr]) if attr.text == "default") {
        attrs.default_variant = true;
        return;
    }
    let Some([name, group, ..]) = tokens.get(start..end) else {
        return;
    };
    if group.text != "(" || group.close + 1 != end {
        return;
    }
    if matches!(name.text, "cfg" | "cfg_attr") {
        attrs.custom = true;
    }
    if name.text == "derive" {
        for (first, last) in split_items(tokens, start + 2, group.close) {
            if first < last {
                attrs.derive_default |= tokens[last - 1].text == "Default";
                attrs.deserialize |= tokens[last - 1].text == "Deserialize";
            }
        }
    }
    if name.text != "serde" {
        return;
    }
    for (first, last) in split_items(tokens, start + 2, group.close) {
        let item = &tokens[first..last];
        let literal = match item {
            [_, equals, value] if equals.text == "=" && value.kind == Kind::Literal => {
                Some(value.text)
            }
            _ => None,
        };
        let Some(attr) = item.first() else { continue };
        match (attr.text, item.len(), literal) {
            ("default", 1, _) => attrs.default = Some((None, attr.line)),
            ("default", _, Some(v)) => attrs.default = Some((Some(v), attr.line)),
            ("skip_serializing_if", _, Some(v)) => attrs.skip_if = Some((v, attr.line)),
            ("rename", _, Some(v)) => attrs.rename = Some((v, attr.line)),
            ("rename_all", _, Some(v)) => attrs.rename_all = Some(v),
            ("deny_unknown_fields", 1, _) => attrs.deny_unknown = Some(attr.line),
            ("other", 1, _) => attrs.other = Some(attr.line),
            ("tag", _, Some(_)) => attrs.tag = true,
            ("content", _, Some(_)) => (),
            ("serialize_with" | "skip_serializing" | "bound", _, _) => (),
            _ => attrs.custom = true,
        }
    }
}

fn attributes<'a>(tokens: &[Token<'a>], mut start: usize, end: usize) -> (usize, Attributes<'a>) {
    let mut attrs = Attributes::default();
    while start + 1 < end && tokens[start].text == "#" && tokens[start + 1].text == "[" {
        let close = tokens[start + 1].close;
        read_attributes(tokens, start + 2, close, &mut attrs);
        start = close + 1;
    }
    (start, attrs)
}

fn before_item<'a>(tokens: &[Token<'a>], at: usize) -> Attributes<'a> {
    let mut first = at;
    if first > 0 && tokens[first - 1].text == ")" {
        let open = tokens[first - 1].close;
        if open > 0 && tokens[open - 1].text == "pub" {
            first = open;
        }
    }
    if first > 0 && tokens[first - 1].text == "pub" {
        first -= 1;
    }
    let end = first;
    while first > 0 && tokens[first - 1].text == "]" {
        let open = tokens[first - 1].close;
        if open == 0 || tokens[open - 1].text != "#" {
            break;
        }
        first = open - 1;
    }
    attributes(tokens, first, end).1
}

fn items<'a>(tokens: &[Token<'a>], kind: &str) -> Vec<Item<'a>> {
    tokens
        .iter()
        .enumerate()
        .filter_map(|(at, token)| {
            if token.opaque || token.text != kind {
                return None;
            }
            let tail = tokens.get(at + 1..at + 3)?;
            (tail[0].kind == Kind::Word && identifier(tail[0].text) && tail[1].text == "{").then(
                || Item {
                    name: tail[0].text,
                    name_at: at + 1,
                    body: at + 2,
                    attributes: before_item(tokens, at),
                },
            )
        })
        .collect()
}

fn fields<'a>(tokens: &'a [Token<'a>], item: &Item<'a>) -> Vec<Field<'a>> {
    split_items(tokens, item.body + 1, tokens[item.body].close)
        .into_iter()
        .filter_map(|(start, end)| {
            let (mut pos, attributes) = attributes(tokens, start, end);
            if tokens.get(pos)?.text == "pub" {
                pos += 1;
                if tokens.get(pos)?.text == "(" {
                    pos = tokens[pos].close + 1;
                }
            }
            let [name, colon, ty @ ..] = tokens.get(pos..end)? else {
                return None;
            };
            (name.kind == Kind::Word
                && identifier(name.text)
                && colon.text == ":"
                && !ty.is_empty())
            .then_some(Field {
                name: name.text,
                line: name.line,
                ty,
                attributes,
            })
        })
        .collect()
}

fn type_label(ty: &[Token<'_>]) -> Option<String> {
    if ty.len() > 24
        || ty.iter().any(|t| match t.kind {
            Kind::Word => !identifier(t.text),
            Kind::Punct => !matches!(t.text, "::" | "<" | ">" | ","),
            _ => true,
        })
    {
        return None;
    }
    Some(ty.iter().map(|t| t.text).collect())
}

fn base_type<'a>(ty: &'a [Token<'a>]) -> Option<(&'a str, &'a [Token<'a>])> {
    let head = ty.iter().position(|t| t.text == "<").unwrap_or(ty.len());
    let name = ty.get(head.checked_sub(1)?)?.text;
    let args = if head == ty.len() {
        &[][..]
    } else {
        if ty.last()?.text != ">" {
            return None;
        }
        &ty[head + 1..ty.len() - 1]
    };
    Some((name, args))
}

fn wire_name(name: &str, rule: Option<&str>, variant: bool) -> Option<String> {
    let snake = || {
        let mut out = String::new();
        for (i, ch) in name.chars().enumerate() {
            if i > 0 && ch.is_ascii_uppercase() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        }
        out
    };
    let label = match (rule, variant) {
        (None, _) | (Some("PascalCase"), true) | (Some("snake_case" | "lowercase"), false) => {
            name.to_owned()
        }
        (Some("snake_case"), true) => snake(),
        (Some("kebab-case"), true) => snake().replace('_', "-"),
        (Some("kebab-case"), false) => name.replace('_', "-"),
        (Some("SCREAMING_SNAKE_CASE"), true) => snake().to_ascii_uppercase(),
        (Some("SCREAMING_SNAKE_CASE" | "UPPERCASE"), false) | (Some("UPPERCASE"), true) => {
            name.to_ascii_uppercase()
        }
        (Some("lowercase"), true) => name.to_ascii_lowercase(),
        (Some("camelCase"), true) => format!("{}{}", name[..1].to_ascii_lowercase(), &name[1..]),
        _ => return None,
    };
    Some(label)
}

fn safe_wire(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 64
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && label.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !(label.len() >= 24 && label.bytes().all(|b| b.is_ascii_alphanumeric()))
        && !secret_marker(label)
}

struct EnumEvidence {
    variants: Vec<(u32, String)>,
    fallback: Option<(u32, String)>,
    literal_labels: bool,
    tagged: bool,
    derived_default: Option<(u32, String)>,
}

fn enum_evidence(tokens: &[Token<'_>], item: &Item<'_>) -> Option<EnumEvidence> {
    let mut variants = Vec::new();
    let mut fallback = None;
    let mut labels = BTreeSet::new();
    // Tagged/payload variants are declared labels, not a claim about the
    // complete accepted JSON shape or the result of custom deserialization.
    let mut literal_labels =
        item.attributes.deserialize && !item.attributes.custom && !item.attributes.tag;
    let mut derived_default = None;
    for (first, end) in split_items(tokens, item.body + 1, tokens[item.body].close) {
        let (start, attrs) = attributes(tokens, first, end);
        let name = tokens.get(start)?;
        if !identifier(name.text) || variants.len() >= 12 {
            return None;
        }
        literal_labels &= start + 1 == end && !attrs.custom;
        if item.attributes.derive_default && attrs.default_variant && start + 1 == end {
            if derived_default.is_some() {
                return None;
            }
            derived_default = Some((name.line, name.text.to_owned()));
        }
        let label = match attrs.rename {
            Some((label, _)) => label.to_owned(),
            None => wire_name(name.text, item.attributes.rename_all, true)?,
        };
        if !safe_wire(&label) || !labels.insert(label.clone()) {
            return None;
        }
        variants.push((attrs.rename.map_or(name.line, |(_, line)| line), label));
        if let Some(line) = attrs.other {
            if fallback.is_some() {
                return None;
            }
            fallback = Some((line, name.text.to_owned()));
        }
    }
    (!variants.is_empty()).then_some(EnumEvidence {
        variants,
        fallback,
        literal_labels,
        tagged: item.attributes.tag && !item.attributes.custom,
        derived_default,
    })
}

fn literal(tokens: &[Token<'_>]) -> Option<(u32, String)> {
    let [token] = tokens else { return None };
    let value = match token.kind {
        Kind::Word if matches!(token.text, "None" | "true" | "false") => token.text.to_owned(),
        Kind::Word if token.text.len() <= 9 && token.text.bytes().all(|b| b.is_ascii_digit()) => {
            token.text.to_owned()
        }
        Kind::Literal if token.text.is_empty() => "empty string".to_owned(),
        Kind::Literal | Kind::Opaque => "string or opaque literal (value withheld)".to_owned(),
        _ => return None,
    };
    Some((token.line, value))
}

fn const_literal(tokens: &[Token<'_>], name: &str, parent: Option<usize>) -> Option<(u32, String)> {
    let mut declarations = tokens.windows(3).enumerate().filter(|(_, parts)| {
        !parts[0].opaque
            && parts[0].parent == parent
            && parts[0].text == "const"
            && parts[1].text == name
            && parts[2].text == ":"
    });
    let (start, _) = declarations.next()?;
    if declarations.next().is_some() {
        return None;
    }
    let end = (start + 3..tokens.len())
        .find(|&i| tokens[i].parent == parent && matches!(tokens[i].text, "=" | ";" | "}"))?;
    if tokens[end].text != "=" || tokens.get(end + 2)?.text != ";" {
        return None;
    }
    literal(&tokens[end + 1..end + 2])
}

fn simple_value(
    tokens: &[Token<'_>],
    expression: &[Token<'_>],
    parent: Option<usize>,
) -> Option<(u32, String)> {
    literal(expression).or_else(|| {
        let [name] = expression else { return None };
        identifier(name.text)
            .then(|| const_literal(tokens, name.text, parent))
            .flatten()
    })
}

fn default_function(
    tokens: &[Token<'_>],
    name: &str,
    parent: Option<usize>,
) -> Option<(u32, String)> {
    let mut found = tokens.windows(3).enumerate().filter(|(_, part)| {
        !part[0].opaque
            && part[0].parent == parent
            && part[0].text == "fn"
            && part[1].text == name
            && part[2].text == "("
            && part[2].close != 0
    });
    let (start, parts) = found.next()?;
    if found.next().is_some() || parts[2].close != start + 3 {
        return None;
    }
    let body = (start + 4..tokens.len())
        .find(|&i| tokens[i].parent == parent && matches!(tokens[i].text, "{" | ";" | "}"))?;
    if tokens[body].text != "{" || tokens[body].close <= body {
        return None;
    }
    if before_item(tokens, start).custom {
        return None;
    }
    let expression = &tokens[body + 1..tokens[body].close];
    let expression = match expression {
        [first, inner @ .., last] if first.text == "return" && last.text == ";" => inner,
        _ => expression,
    };
    simple_value(tokens, expression, parent)
}

fn owner_default(tokens: &[Token<'_>], owner: &Item<'_>, field: &str) -> Option<(u32, String)> {
    let parent = tokens[owner.name_at].parent;
    let mut impls = tokens.windows(5).enumerate().filter(|(_, part)| {
        part[0].parent == parent
            && !part[0].opaque
            && ["impl", "Default", "for", owner.name, "{"]
                .into_iter()
                .eq(part.iter().map(|t| t.text))
    });
    let (start, _) = impls.next()?;
    if impls.next().is_some() || before_item(tokens, start).custom {
        return None;
    }
    let implementation = start + 4;
    let mut methods = tokens[implementation + 1..tokens[implementation].close]
        .windows(8)
        .enumerate()
        .filter(|(_, part)| {
            part[0].parent == Some(implementation)
                && ["fn", "default", "(", ")", "->", "Self", "{"]
                    .into_iter()
                    .eq(part[..7].iter().map(|t| t.text))
                && (part[7].text == "Self" || part[7].text == owner.name)
        });
    let (offset, _) = methods.next()?;
    if methods.next().is_some() {
        return None;
    }
    let method = implementation + 1 + offset + 6;
    let body = method + 2;
    if tokens.get(body)?.text != "{" || tokens[body].close + 1 != tokens[method].close {
        return None;
    }
    for (start, end) in split_items(tokens, body + 1, tokens[body].close) {
        let [name, colon, value @ ..] = &tokens[start..end] else {
            continue;
        };
        if name.text == field && colon.text == ":" {
            return simple_value(tokens, value, parent);
        }
    }
    None
}

fn builtin_default(ty: &str) -> Option<&'static str> {
    match ty {
        "Option" => Some("None"),
        "bool" => Some("false"),
        "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64" | "i128"
        | "isize" | "f32" | "f64" => Some("0"),
        "String" => Some("empty string"),
        "Vec" => Some("empty sequence"),
        "HashMap" | "BTreeMap" => Some("empty map"),
        _ => None,
    }
}

fn describe(tokens: &[Token<'_>], owner: &Item<'_>, field: &Field<'_>) -> Option<Evidence> {
    let (outer, args) = base_type(field.ty)?;
    let optional = outer == "Option" && !args.is_empty();
    let inner = if optional { base_type(args)?.0 } else { outer };
    let parent = tokens[owner.name_at].parent;
    let mut enum_types = items(tokens, "enum")
        .into_iter()
        .filter(|item| item.name == inner && tokens[item.name_at].parent == parent);
    let enumeration = enum_types
        .next()
        .filter(|_| enum_types.next().is_none())
        .and_then(|item| enum_evidence(tokens, &item));
    let attrs = &field.attributes;
    let container = &owner.attributes;
    let mut notes = vec![(
        field.line,
        format!("Option wrapper: {}.", if optional { "yes" } else { "no" }),
    )];
    if let Some((name, line)) = attrs.rename.filter(|(name, _)| safe_wire(name)) {
        notes.push((line, format!("Serde field rename: {name}.")));
    }
    if let Some((name, line)) = attrs.skip_if {
        let name = if name.split("::").all(identifier) {
            name
        } else {
            "predicate"
        };
        notes.push((
            line,
            format!("Serde skips serialization when {name} returns true."),
        ));
    }
    if let Some(line) = container.deny_unknown {
        notes.push((line, "Serde container denies unknown object fields.".into()));
    }
    let known_type =
        builtin_default(inner).is_some() || enumeration.as_ref().is_some_and(|e| e.literal_labels);
    let default = || {
        let default_of_type = || {
            builtin_default(outer)
                .map(|value| (field.line, value.to_owned()))
                .or_else(|| {
                    (!optional)
                        .then(|| enumeration.as_ref()?.derived_default.clone())
                        .flatten()
                })
        };
        let default_of_owner = || {
            owner_default(tokens, owner, field.name)
                .or_else(|| container.derive_default.then(default_of_type).flatten())
        };
        if let Some((function, line)) = attrs.default {
            let value = match function {
                Some(name) => default_function(tokens, name, parent),
                None => default_of_type(),
            };
            ("Serde field default", line, value)
        } else if let Some((function, line)) = container.default {
            let value = if function.is_none() {
                default_of_owner()
            } else {
                None
            };
            ("Serde container default", line, value)
        } else if optional {
            (
                "Serde implicit Option default",
                field.line,
                default_of_type(),
            )
        } else {
            (
                "Rust Default",
                tokens[owner.name_at].line,
                default_of_owner(),
            )
        }
    };
    let (label, line, value) = default();
    if let Some((Some(name), line)) = attrs.default {
        let name = if name.split("::").all(identifier) {
            name
        } else {
            "function"
        };
        notes.push((line, format!("Serde field default function: {name}.")));
    }
    let determinate = container.deserialize && !container.custom && !attrs.custom;
    if let Some((value_line, value)) = value
        .as_ref()
        .filter(|_| determinate || label == "Rust Default")
    {
        notes.push((*value_line, format!("{label}: {value}.")));
    } else {
        notes.push((
            line,
            format!("{label}: not determined from the declaration."),
        ));
    }
    let (omitted, null, empty) = if determinate {
        let omitted = if (attrs.default.is_some() || container.default.is_some() || optional)
            && value.is_some()
        {
            "uses the cited default"
        } else if attrs.default.is_some() || container.default.is_some() {
            "uses a default not determined from the declaration"
        } else {
            "rejected"
        };
        let null = if optional {
            "decodes to None"
        } else if known_type {
            "rejected"
        } else {
            "not determined from the declaration"
        };
        let empty = match inner {
            "String" => "empty string decodes to an empty string",
            "Vec" => "empty sequence accepted; empty string rejected",
            "HashMap" | "BTreeMap" => "empty map accepted; empty string rejected",
            _ if known_type => "empty string rejected",
            _ => "not determined from the declaration",
        };
        (omitted, null, empty)
    } else {
        (
            "not determined from the declaration",
            "not determined from the declaration",
            "not determined from the declaration",
        )
    };
    notes.push((
        line,
        format!("Omitted: {omitted}. Null: {null}. Empty: {empty}."),
    ));
    if let Some(e) = enumeration {
        for (line, label) in e.variants {
            let label_type = if e.literal_labels {
                "Accepted enum value"
            } else {
                "Declared enum label"
            };
            notes.push((line, format!("{label_type}: {label}.")));
        }
        if let Some((line, variant)) = e.fallback {
            notes.push((line, format!("Serde other variant: {variant}.")));
            if e.tagged {
                notes.push((
                    line,
                    "Unknown enum tags decode to the Serde other variant.".into(),
                ));
            }
        } else if e.literal_labels {
            notes.push((field.line, "Unknown enum values are rejected.".into()));
        } else {
            notes.push((
                field.line,
                "Unknown enum values: not determined from the declaration.".into(),
            ));
        }
    }
    Some(Evidence {
        owner: owner.name.into(),
        field: field.name.into(),
        rust_type: type_label(field.ty)?,
        line: field.line,
        notes,
    })
}

pub(super) fn inspect(
    text: &str,
    selector: &str,
    observed: &BTreeSet<u32>,
    cancel: &AtomicBool,
) -> Option<Evidence> {
    let tokens = lex(text, cancel)?;
    let (owner, name) = selector
        .split_once('.')
        .map_or((None, selector), |(o, f)| (Some(o), f));
    let mut result = None;
    for item in items(&tokens, "struct")
        .into_iter()
        .filter(|item| owner.is_none_or(|o| o == item.name))
    {
        for field in fields(&tokens, &item) {
            let wire = field
                .attributes
                .rename
                .map(|(name, _)| name.to_owned())
                .or_else(|| wire_name(field.name, item.attributes.rename_all, false));
            if field.name != name && wire.as_deref() != Some(name) {
                continue;
            }
            let start = field
                .attributes
                .default
                .map_or(field.line, |(_, line)| line);
            if observed.range(start..=field.line).next().is_none() {
                continue;
            }
            if result.is_some() {
                return None;
            }
            result = Some(describe(&tokens, &item, &field)?);
        }
    }
    result
}

pub(super) fn history_line(
    text: &str,
    evidence: &Evidence,
    cancel: &AtomicBool,
) -> Option<Option<u32>> {
    let tokens = lex(text, cancel)?;
    let found = items(&tokens, "struct")
        .into_iter()
        .filter(|item| item.name == evidence.owner)
        .flat_map(|item| fields(&tokens, &item))
        .filter(|field| field.name == evidence.field)
        .map(|field| field.line)
        .collect::<Vec<_>>();
    match found.as_slice() {
        [] => Some(None),
        [line] => Some(Some(*line)),
        _ => None,
    }
}
