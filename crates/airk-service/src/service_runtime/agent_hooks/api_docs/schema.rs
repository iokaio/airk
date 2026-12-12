// SPDX-License-Identifier: Apache-2.0
//! Read the documented declaration from a bounded Rust token stream.

use super::{
    super::{
        behavior::syntax::{Kind, Token, lex},
        budget::ScanBudget,
        render::{CitationStyle, FactText, TokenKind, render_token},
    },
    cite,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default)]
struct Attributes<'a> {
    default: Option<(Option<&'a str>, u32)>,
    skip_if: Option<(&'a str, u32)>,
    rename: Option<(&'a str, u32)>,
    rename_all: Option<(&'a str, u32)>,
    deny_unknown: Option<u32>,
    other: Option<u32>,
    tag: bool,
    default_variant: bool,
    derive_default: bool,
    deserialize: bool,
    custom: bool,
    conditional: bool,
    ambiguous_wire_name: bool,
}

#[derive(Clone, Copy)]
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

pub(super) struct Declaration {
    pub(super) owner: String,
    pub(super) field: String,
    pub(super) rust_type: Vec<String>,
    pub(super) line: u32,
    notes: Vec<(u32, Note)>,
}

enum Note {
    Static(&'static str),
    Identifier(&'static str, String, &'static str),
    Label(&'static str, String),
    Default(&'static str, DefaultValue),
    Decode {
        omitted: &'static str,
        null: &'static str,
        empty: &'static str,
    },
}

#[derive(Clone)]
enum DefaultValue {
    Static(&'static str),
    Number(String),
    Variant(String),
}

impl Declaration {
    pub(super) fn render_notes(
        &self,
        text: &mut FactText,
        path: &str,
        style: CitationStyle,
        scan: &ScanBudget<'_>,
    ) -> Option<()> {
        for note in scan.iter(&self.notes) {
            let (line, note) = note.ok()?;
            cite(text, path, Some(*line), style)?;
            text.literal(" — ")?;
            match note {
                Note::Static(statement) => text.literal(statement)?,
                Note::Identifier(prefix, name, suffix) => {
                    text.literal(prefix)?;
                    text.push(&render_token(TokenKind::Identifier, name)?)?;
                    text.literal(suffix)?;
                }
                Note::Label(prefix, name) => {
                    text.literal(prefix)?;
                    text.push(&render_token(TokenKind::Value, name)?)?;
                    text.literal(".")?;
                }
                Note::Default(prefix, value) => {
                    text.literal(prefix)?;
                    text.literal(": ")?;
                    match value {
                        DefaultValue::Static(value) => text.literal(value)?,
                        DefaultValue::Number(value) => {
                            text.push(&render_token(TokenKind::Value, value)?)?
                        }
                        DefaultValue::Variant(name) => {
                            text.push(&render_token(TokenKind::Identifier, name)?)?
                        }
                    }
                    text.literal(".")?;
                }
                Note::Decode {
                    omitted,
                    null,
                    empty,
                } => {
                    text.literal("Omitted: ")?;
                    text.literal(omitted)?;
                    text.literal(". Null: ")?;
                    text.literal(null)?;
                    text.literal(". Empty: ")?;
                    text.literal(empty)?;
                    text.literal(".")?;
                }
            }
            text.literal("\n")?;
        }
        Some(())
    }
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.as_bytes()[0].is_ascii_alphabetic()
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && render_token(TokenKind::Identifier, text).is_some()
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
        attrs.conditional = true;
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
            ("rename", _, Some(v)) => {
                attrs.ambiguous_wire_name |= attrs.rename.replace((v, attr.line)).is_some();
            }
            ("rename_all", _, Some(v)) => {
                attrs.ambiguous_wire_name |= attrs.rename_all.replace((v, attr.line)).is_some();
            }
            ("rename" | "rename_all", _, _) => attrs.ambiguous_wire_name = true,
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

fn items<'a>(tokens: &[Token<'a>], kind: &str, scan: &ScanBudget<'_>) -> Option<Vec<Item<'a>>> {
    let mut found = Vec::new();
    for item in scan.iter(tokens.iter().enumerate()) {
        let (at, token) = item.ok()?;
        if token.parent.is_some() || token.opaque || token.text != kind {
            continue;
        }
        let Some([name, body]) = tokens.get(at + 1..at + 3) else {
            continue;
        };
        if name.kind == Kind::Word && identifier(name.text) && body.text == "{" {
            if found.len() == 64 {
                return None;
            }
            found.push(Item {
                name: name.text,
                name_at: at + 1,
                body: at + 2,
                attributes: before_item(tokens, at),
            });
        }
    }
    Some(found)
}

fn fields<'a>(
    tokens: &'a [Token<'a>],
    item: &Item<'a>,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Field<'a>>> {
    let mut fields = Vec::new();
    for span in scan.iter(split_items(tokens, item.body + 1, tokens[item.body].close)) {
        let (start, end) = span.ok()?;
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
        if name.kind != Kind::Word || colon.text != ":" || ty.is_empty() {
            return None;
        }
        fields.push(Field {
            name: name.text,
            line: name.line,
            ty,
            attributes,
        });
    }
    Some(fields)
}

fn declaration_tokens<'a>(source: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<Token<'a>>> {
    let tokens = lex(source, scan.token().flag())?;
    for window in scan.iter(tokens.windows(4)) {
        let window = window.ok()?;
        if window[0].parent.is_none()
            && window[0].text == "#"
            && window[1].text == "!"
            && window[2].text == "["
            && matches!(window[3].text, "cfg" | "cfg_attr")
        {
            return None;
        }
    }
    Some(tokens)
}

fn type_label(ty: &[Token<'_>]) -> Option<Vec<String>> {
    if ty.len() > 24
        || ty.iter().any(|t| match t.kind {
            Kind::Word => !identifier(t.text),
            Kind::Punct => !matches!(t.text, "::" | "<" | ">" | ","),
            _ => true,
        })
    {
        return None;
    }
    Some(ty.iter().map(|t| t.text.to_owned()).collect())
}

fn base_type<'a>(ty: &'a [Token<'a>]) -> Option<(&'a str, &'a [Token<'a>])> {
    let head = ty.iter().position(|t| t.text == "<").unwrap_or(ty.len());
    let [name] = ty.get(..head)? else {
        return None;
    };
    if name.kind != Kind::Word {
        return None;
    }
    let name = name.text;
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
        (Some("camelCase" | "PascalCase"), false) => {
            let mut output = String::with_capacity(name.len());
            let mut capital = rule == Some("PascalCase");
            for ch in name.chars() {
                if ch == '_' {
                    capital = true;
                } else {
                    output.push(if capital { ch.to_ascii_uppercase() } else { ch });
                    capital = false;
                }
            }
            if rule == Some("camelCase") {
                output.get_mut(..1)?.make_ascii_lowercase();
            }
            output
        }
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
        && render_token(TokenKind::Value, label).is_some()
}

struct EnumEvidence {
    variants: Vec<(u32, String)>,
    fallback: Option<(u32, String)>,
    literal_labels: bool,
    tagged: bool,
    derived_default: Option<(u32, DefaultValue)>,
}

fn enum_evidence(
    tokens: &[Token<'_>],
    item: &Item<'_>,
    scan: &ScanBudget<'_>,
) -> Option<EnumEvidence> {
    if item.attributes.conditional || item.attributes.ambiguous_wire_name {
        return None;
    }
    let mut variants = Vec::new();
    let mut fallback = None;
    let mut labels = BTreeSet::new();
    // Tagged/payload variants are declared labels, not a claim about the
    // complete accepted JSON shape or the result of custom deserialization.
    let mut literal_labels =
        item.attributes.deserialize && !item.attributes.custom && !item.attributes.tag;
    let mut derived_default = None;
    for part in scan.iter(split_items(tokens, item.body + 1, tokens[item.body].close)) {
        let (first, end) = part.ok()?;
        let (start, attrs) = attributes(tokens, first, end);
        let name = tokens.get(start)?;
        if !identifier(name.text)
            || attrs.conditional
            || attrs.ambiguous_wire_name
            || variants.len() >= 12
        {
            return None;
        }
        literal_labels &= start + 1 == end && !attrs.custom;
        if item.attributes.derive_default && attrs.default_variant && start + 1 == end {
            if derived_default.is_some() {
                return None;
            }
            derived_default = Some((name.line, DefaultValue::Variant(name.text.to_owned())));
        }
        let label = match attrs.rename {
            Some((label, _)) => label.to_owned(),
            None => wire_name(
                name.text,
                item.attributes.rename_all.map(|(rule, _)| rule),
                true,
            )?,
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

fn literal(tokens: &[Token<'_>]) -> Option<(u32, DefaultValue)> {
    let [token] = tokens else { return None };
    let value = match token.kind {
        Kind::Word if token.text == "None" => DefaultValue::Static("None"),
        Kind::Word if token.text == "true" => DefaultValue::Static("true"),
        Kind::Word if token.text == "false" => DefaultValue::Static("false"),
        Kind::Word if token.text.len() <= 9 && token.text.bytes().all(|b| b.is_ascii_digit()) => {
            DefaultValue::Number(token.text.to_owned())
        }
        Kind::Literal if token.text.is_empty() => DefaultValue::Static("empty string"),
        Kind::Literal | Kind::Opaque => {
            DefaultValue::Static("string or opaque literal (value withheld)")
        }
        _ => return None,
    };
    Some((token.line, value))
}

fn const_literal(
    tokens: &[Token<'_>],
    name: &str,
    parent: Option<usize>,
) -> Option<(u32, DefaultValue)> {
    let mut declarations = tokens.windows(3).enumerate().filter(|(_, parts)| {
        !parts[0].opaque
            && parts[0].parent == parent
            && parts[0].text == "const"
            && parts[1].text == name
            && parts[2].text == ":"
    });
    let (start, _) = declarations.next()?;
    if declarations.next().is_some() || before_item(tokens, start).conditional {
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
    scan: &ScanBudget<'_>,
) -> Option<(u32, DefaultValue)> {
    literal(expression).or_else(|| {
        let [name] = expression else { return None };
        identifier(name.text)
            .then(|| {
                scan.charge_matches(tokens.len()).ok()?;
                const_literal(tokens, name.text, parent)
            })
            .flatten()
    })
}

fn default_function(
    tokens: &[Token<'_>],
    name: &str,
    parent: Option<usize>,
    scan: &ScanBudget<'_>,
) -> Option<(u32, DefaultValue)> {
    scan.charge_matches(tokens.len()).ok()?;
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
    if before_item(tokens, start).conditional {
        return None;
    }
    let expression = &tokens[body + 1..tokens[body].close];
    let expression = match expression {
        [first, inner @ .., last] if first.text == "return" && last.text == ";" => inner,
        _ => expression,
    };
    simple_value(tokens, expression, parent, scan)
}

fn owner_default(
    tokens: &[Token<'_>],
    owner: &Item<'_>,
    field: &str,
    scan: &ScanBudget<'_>,
) -> Option<(u32, DefaultValue)> {
    scan.charge_matches(tokens.len()).ok()?;
    let parent = tokens[owner.name_at].parent;
    let mut impls = tokens.windows(5).enumerate().filter(|(_, part)| {
        part[0].parent == parent
            && !part[0].opaque
            && ["impl", "Default", "for", owner.name, "{"]
                .into_iter()
                .eq(part.iter().map(|t| t.text))
    });
    let (start, _) = impls.next()?;
    if impls.next().is_some() || before_item(tokens, start).conditional {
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
    let method_start = implementation + 1 + offset;
    if before_item(tokens, method_start).conditional {
        return None;
    }
    let method = method_start + 6;
    let body = method + 2;
    if tokens.get(body)?.text != "{" || tokens[body].close + 1 != tokens[method].close {
        return None;
    }
    for (start, end) in split_items(tokens, body + 1, tokens[body].close) {
        let [name, colon, value @ ..] = &tokens[start..end] else {
            continue;
        };
        if name.text == field && colon.text == ":" {
            return simple_value(tokens, value, parent, scan);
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

fn describe(
    tokens: &[Token<'_>],
    owner: &Item<'_>,
    field: &Field<'_>,
    wire: Option<(&str, u32)>,
    scan: &ScanBudget<'_>,
) -> Option<Declaration> {
    let (outer, args) = base_type(field.ty)?;
    let optional = outer == "Option" && !args.is_empty();
    let inner = if optional { base_type(args)?.0 } else { outer };
    let parent = tokens[owner.name_at].parent;
    let mut enum_types = items(tokens, "enum", scan)?
        .into_iter()
        .filter(|item| item.name == inner && tokens[item.name_at].parent == parent);
    let enumeration = enum_types
        .next()
        .filter(|_| enum_types.next().is_none())
        .and_then(|item| enum_evidence(tokens, &item, scan));
    let attrs = &field.attributes;
    let container = &owner.attributes;
    let determinate = container.deserialize && !container.custom && !attrs.custom;
    let mut notes = vec![(
        field.line,
        Note::Static(if optional {
            "Option wrapper: yes."
        } else {
            "Option wrapper: no."
        }),
    )];
    if let Some((name, line)) = wire {
        let label = if attrs.rename.is_some() {
            "Serde field rename: "
        } else {
            "Serde field name under rename_all: "
        };
        notes.push((line, Note::Label(label, name.to_owned())));
    }
    if let Some((name, line)) = attrs.skip_if {
        notes.push((
            line,
            Note::Identifier(
                "Serde skips serialization when ",
                name.to_owned(),
                " returns true.",
            ),
        ));
    }
    if let Some(line) = container.deny_unknown {
        notes.push((
            line,
            Note::Static("Serde container denies unknown object fields."),
        ));
    }
    let known_type =
        builtin_default(inner).is_some() || enumeration.as_ref().is_some_and(|e| e.literal_labels);
    let default_of_type = || {
        builtin_default(outer)
            .map(|value| (field.line, DefaultValue::Static(value)))
            .or_else(|| {
                (!optional)
                    .then(|| enumeration.as_ref()?.derived_default.clone())
                    .flatten()
            })
    };
    let default_of_owner = || {
        owner_default(tokens, owner, field.name, scan)
            .or_else(|| container.derive_default.then(default_of_type).flatten())
    };
    let (label, line, value) = if let Some((function, line)) = attrs.default {
        let value = match function {
            Some(name) => default_function(tokens, name, parent, scan),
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
    };
    if let Some((Some(name), line)) = attrs.default {
        notes.push((
            line,
            Note::Identifier("Serde field default function: ", name.to_owned(), "."),
        ));
    }
    if let Some((value_line, value)) = value
        .as_ref()
        .filter(|_| determinate || label == "Rust Default")
    {
        notes.push((*value_line, Note::Default(label, value.clone())));
    } else {
        notes.push((
            line,
            Note::Default(
                label,
                DefaultValue::Static("not determined from the declaration"),
            ),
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
        Note::Decode {
            omitted,
            null,
            empty,
        },
    ));
    if let Some(e) = enumeration {
        let accepts_labels = determinate && e.literal_labels;
        for (line, label) in e.variants {
            let label_type = if accepts_labels {
                "Accepted enum value: "
            } else {
                "Declared enum label: "
            };
            notes.push((line, Note::Label(label_type, label)));
        }
        if let Some((line, variant)) = e.fallback {
            notes.push((
                line,
                Note::Identifier("Serde other variant: ", variant, "."),
            ));
            if determinate && e.tagged {
                notes.push((
                    line,
                    Note::Static("Unknown enum tags decode to the Serde other variant."),
                ));
            }
        } else if accepts_labels {
            notes.push((
                field.line,
                Note::Static("Unknown enum values are rejected."),
            ));
        } else {
            notes.push((
                field.line,
                Note::Static("Unknown enum values: not determined from the declaration."),
            ));
        }
    }
    scan.charge_matches(0).ok()?;
    Some(Declaration {
        owner: owner.name.into(),
        field: field.name.into(),
        rust_type: type_label(field.ty)?,
        line: field.line,
        notes,
    })
}

fn assigned_wire_name(
    field: &Field<'_>,
    container: &Attributes<'_>,
) -> Option<Option<(String, u32)>> {
    if field.attributes.ambiguous_wire_name || container.ambiguous_wire_name {
        return None;
    }
    if let Some((name, line)) = field.attributes.rename {
        return Some(Some((name.to_owned(), line)));
    }
    let Some((rule, line)) = container.rename_all else {
        return Some(None);
    };
    Some(Some((wire_name(field.name, Some(rule), false)?, line)))
}

pub(super) fn inspect(
    text: &str,
    selector: &str,
    observed: &BTreeSet<u32>,
    scan: &ScanBudget<'_>,
) -> Option<Declaration> {
    let tokens = declaration_tokens(text, scan)?;
    let (owner, name) = selector
        .split_once('.')
        .map_or((None, selector), |(o, f)| (Some(o), f));
    let mut selected = None;
    for item in items(&tokens, "struct", scan)? {
        if owner.is_some_and(|owner| owner != item.name) {
            continue;
        }
        for field in fields(&tokens, &item, scan)? {
            let assignment = assigned_wire_name(&field, &item.attributes);
            if field.name != name
                && assignment
                    .as_ref()
                    .and_then(Option::as_ref)
                    .is_none_or(|(label, _)| label != name)
            {
                continue;
            }
            let start = field
                .attributes
                .default
                .map_or(field.line, |(_, line)| line);
            if observed.range(start..=field.line).next().is_none() {
                continue;
            }
            if selected.is_some() || item.attributes.conditional || field.attributes.conditional {
                return None;
            }
            selected = Some((item, field, assignment?));
        }
    }
    let (item, field, assignment) = selected?;
    describe(
        &tokens,
        &item,
        &field,
        assignment
            .as_ref()
            .map(|(name, line)| (name.as_str(), *line)),
        scan,
    )
}

pub(super) fn history_line(
    text: &str,
    declaration: &Declaration,
    scan: &ScanBudget<'_>,
) -> Option<Option<u32>> {
    let tokens = declaration_tokens(text, scan)?;
    let mut line = None;
    for item in items(&tokens, "struct", scan)? {
        if item.name != declaration.owner {
            continue;
        }
        for field in fields(&tokens, &item, scan)? {
            if field.name != declaration.field {
                continue;
            }
            if line.is_some()
                || item.attributes.conditional
                || field.attributes.conditional
                || type_label(field.ty)? != declaration.rust_type
            {
                return None;
            }
            line = Some(field.line);
        }
    }
    Some(line)
}
