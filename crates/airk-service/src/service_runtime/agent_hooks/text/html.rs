// SPDX-License-Identifier: Apache-2.0
//! A strict markup subset for attribute visibility and balanced inert subtrees.

use super::{MAX_DEPTH, MarkupAttribute, MarkupSpan, Reader, Result, TextError};
use crate::service_runtime::agent_hooks::budget::ScanBudget;
use std::str;

const MAX_TAG_BYTES: usize = 1024;
const MAX_CAPTURED_ATTRIBUTES: usize = 24;
const VOID: &[&[u8]] = &[
    b"area", b"base", b"br", b"col", b"embed", b"hr", b"img", b"input", b"link", b"meta", b"param",
    b"source", b"track", b"wbr",
];

const MARKDOWN_INERT: &[&[u8]] = &[
    b"pre",
    b"code",
    b"textarea",
    b"del",
    b"s",
    b"strike",
    b"blockquote",
];

#[derive(Default)]
pub(super) struct Markup<'s> {
    stack: Vec<Element<'s>>,
    xml: bool,
    markdown: bool,
}

struct Element<'s> {
    name: &'s [u8],
    hidden: bool,
    suppress_text: bool,
    raw: bool,
    xml: bool,
}

impl<'s> Markup<'s> {
    pub(super) fn new(xml: bool) -> Self {
        Self {
            stack: Vec::new(),
            xml,
            markdown: false,
        }
    }

    pub(super) fn for_markdown() -> Self {
        Self {
            markdown: true,
            ..Self::default()
        }
    }

    pub(super) fn hidden(&self) -> bool {
        self.stack.last().is_some_and(|tag| tag.suppress_text)
    }

    pub(super) fn finish(self) -> Result<()> {
        if self.stack.is_empty() {
            Ok(())
        } else {
            Err(TextError::Unsupported)
        }
    }

    /// Consume one tag, comment, or inert byte. Live text remains for the caller.
    pub(super) fn step(&mut self, reader: &mut Reader<'s, '_, '_>) -> Result<bool> {
        if let Some(tag) = self.stack.last().filter(|tag| tag.raw) {
            if closing_for(reader.rest(), tag.name) {
                self.tag(reader)?;
            } else {
                reader.skip(1)?;
            }
            return Ok(true);
        }
        if reader.see(b"<!--") {
            if reader.capture_markup {
                reader.spans.markup_comments = true;
            }
            reader.skip(4)?;
            reader.skip_through(b"-->")?;
            return Ok(true);
        }
        if reader.see(b"<![CDATA[") {
            reader.skip(9)?;
            reader.skip_through(b"]]>")?;
            return Ok(true);
        }
        if reader.see(b"<?") {
            reader.skip(2)?;
            reader.skip_through(b"?>")?;
            return Ok(true);
        }
        if reader
            .rest()
            .get(..9)
            .is_some_and(|bytes| bytes.eq_ignore_ascii_case(b"<!doctype"))
        {
            let directive = tag_bytes(reader)?;
            if directive.contains(&b'[') {
                return Err(TextError::Unsupported);
            }
            return Ok(true);
        }
        if reader.see(b"<!") {
            return Err(TextError::Unsupported);
        }
        if reader.see(b"</")
            || (reader.see(b"<") && reader.rest().get(1).is_some_and(u8::is_ascii_alphabetic))
        {
            self.tag(reader)?;
            return Ok(true);
        }
        if self.hidden() {
            reader.skip(1)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn tag(&mut self, reader: &mut Reader<'s, '_, '_>) -> Result<()> {
        let (offset, line) = (reader.at, reader.line);
        let syntax = tag_bytes(reader)?;
        let capture = reader.capture_markup;
        let tag = Tag::parse(syntax, reader.budget, capture)?;
        let inherited_hidden = self.stack.last().is_some_and(|tag| tag.hidden);
        let inherited_suppression = self.hidden();
        let xml = self.stack.last().map_or(self.xml, |parent| parent.xml);
        let raw = name_in(tag.name, &[b"script", b"style"]);
        let hidden = tag.hidden
            || inherited_hidden
            || raw
            || (self.markdown && !xml && name_in(tag.name, MARKDOWN_INERT))
            || name_in(tag.name, &[b"template", b"noscript", b"head"]);
        let (depth, empty) = if tag.closing {
            let parent = self.stack.pop().ok_or(TextError::Unsupported)?;
            let matches = if parent.xml {
                tag.name == parent.name
            } else {
                tag.name.eq_ignore_ascii_case(parent.name)
            };
            if !matches {
                return Err(TextError::Unsupported);
            }
            (self.stack.len(), false)
        } else {
            let xml = xml || tag.name.eq_ignore_ascii_case(b"svg");
            if xml
                && ((!self.xml
                    && !capture
                    && name_in(tag.name, &[b"foreignobject", b"desc", b"title"]))
                    || (capture && tag.name.eq_ignore_ascii_case(b"foreignobject")))
            {
                return Err(TextError::Unsupported);
            }
            let void = !xml && name_in(tag.name, VOID);
            // HTML ignores a self-closing slash on ordinary and raw-text elements.
            if !xml && !void && tag.empty {
                return Err(TextError::Unsupported);
            }
            let empty = void || tag.empty;
            let depth = self.stack.len();
            if !empty {
                if depth == MAX_DEPTH {
                    return Err(TextError::Limit);
                }
                // SVG metadata remains typed markup, but its body cannot supply prose.
                let metadata_channel = capture && xml && name_in(tag.name, &[b"title", b"desc"]);
                self.stack.push(Element {
                    name: tag.name,
                    hidden,
                    suppress_text: hidden || inherited_suppression || metadata_channel,
                    raw: !xml && raw,
                    xml,
                });
            }
            (depth, empty)
        };
        if capture {
            if reader.spans.markup.len() == 2048 {
                return Err(TextError::Limit);
            }
            reader.budget.charge_matches(1)?;
            reader.spans.markup.push(MarkupSpan {
                line,
                offset,
                name: str::from_utf8(tag.name).map_err(|_| TextError::Encoding)?,
                depth,
                closing: tag.closing,
                empty,
                hidden,
                attributes: tag.attributes,
            });
        }
        Ok(())
    }
}

fn closing_for(bytes: &[u8], name: &[u8]) -> bool {
    bytes.strip_prefix(b"</").is_some_and(|rest| {
        rest.get(..name.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
            && rest
                .get(name.len())
                .is_some_and(|byte| *byte == b'>' || byte.is_ascii_whitespace())
    })
}

fn name_in(name: &[u8], names: &[&[u8]]) -> bool {
    names
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

pub(super) fn tag_bytes<'s>(reader: &mut Reader<'s, '_, '_>) -> Result<&'s [u8]> {
    let start = reader.at;
    let mut quoted = None;
    reader.skip(1)?;
    while let Some(&byte) = reader.rest().first() {
        if reader.at - start == MAX_TAG_BYTES {
            return Err(TextError::Limit);
        }
        reader.skip(1)?;
        if let Some(quote) = quoted {
            if byte == quote {
                quoted = None;
            }
        } else {
            match byte {
                b'\'' | b'"' => quoted = Some(byte),
                b'>' => {
                    reader.budget.checkpoint()?;
                    return Ok(&reader.bytes[start + 1..reader.at - 1]);
                }
                b'<' => return Err(TextError::Unsupported),
                _ => {}
            }
        }
    }
    Err(TextError::Unsupported)
}

struct Tag<'s> {
    name: &'s [u8],
    closing: bool,
    empty: bool,
    hidden: bool,
    attributes: Vec<MarkupAttribute<'s>>,
}

impl<'s> Tag<'s> {
    fn parse(mut text: &'s [u8], budget: &ScanBudget<'_>, capture: bool) -> Result<Self> {
        let closing = text.first() == Some(&b'/');
        if closing {
            text = &text[1..];
        }
        let (name, tail) = word(text)?;
        let mut text = tail.trim_ascii();
        if closing && !text.is_empty() {
            return Err(TextError::Unsupported);
        }
        const ATTRIBUTES: [&[u8]; 5] = [
            b"hidden",
            b"aria-hidden",
            b"display",
            b"visibility",
            b"style",
        ];
        let mut attributes = [None; ATTRIBUTES.len()];
        let mut operands: Vec<MarkupAttribute<'s>> = Vec::new();
        while !text.is_empty() && text != b"/" {
            budget.checkpoint()?;
            let (key, tail) = word(text)?;
            text = tail.trim_ascii_start();
            let mut value: &[u8] = b"";
            let assigned = text.strip_prefix(b"=").map(|tail| tail.trim_ascii_start());
            if let Some(after) = assigned {
                (value, text) = attr_value(after)?;
            }
            if capture {
                if operands.len() == MAX_CAPTURED_ATTRIBUTES {
                    return Err(TextError::Limit);
                }
                let name = str::from_utf8(key).map_err(|_| TextError::Encoding)?;
                for previous in budget.iter(&operands) {
                    if previous?.name.eq_ignore_ascii_case(name) {
                        return Err(TextError::Unsupported);
                    }
                }
                budget.charge_matches(1)?;
                operands.push(MarkupAttribute {
                    name,
                    value: assigned
                        .map(|_| str::from_utf8(value))
                        .transpose()
                        .map_err(|_| TextError::Encoding)?,
                    quoted: assigned.is_some_and(|raw| matches!(raw.first(), Some(b'\'' | b'"'))),
                });
            }
            if let Some(index) = ATTRIBUTES
                .iter()
                .position(|name| key.eq_ignore_ascii_case(name))
                && attributes[index].replace(value).is_some()
            {
                return Err(TextError::Unsupported);
            }
        }
        let hidden = hidden_element(attributes)?;
        Ok(Self {
            name,
            closing,
            empty: text == b"/",
            hidden,
            attributes: operands,
        })
    }
}

fn word(text: &[u8]) -> Result<(&[u8], &[u8])> {
    let len = text
        .iter()
        .take_while(|&&byte| byte.is_ascii_alphanumeric() || b":_-.".contains(&byte))
        .count();
    if len == 0 {
        return Err(TextError::Unsupported);
    }
    Ok(text.split_at(len))
}

fn attr_value(text: &[u8]) -> Result<(&[u8], &[u8])> {
    let &first = text.first().ok_or(TextError::Unsupported)?;
    if matches!(first, b'\'' | b'"') {
        let at = text[1..]
            .iter()
            .position(|&byte| byte == first)
            .ok_or(TextError::Unsupported)?;
        return Ok((&text[1..=at], text[at + 2..].trim_ascii_start()));
    }
    let at = text
        .iter()
        .take_while(|byte| !byte.is_ascii_whitespace())
        .count();
    let (value, tail) = text.split_at(at);
    if value.iter().any(|byte| b"\"'<=`".contains(byte)) {
        return Err(TextError::Unsupported);
    }
    Ok((value, tail.trim_ascii_start()))
}

#[derive(Default)]
struct InlineVisibility {
    display: Option<(bool, bool)>,
    visibility: Option<(bool, bool)>,
}

fn literal_value(value: &[u8]) -> Result<&[u8]> {
    if !value.is_ascii() || value.iter().any(|byte| b"&\\/*".contains(byte)) {
        return Err(TextError::Unsupported);
    }
    Ok(value.trim_ascii())
}

fn hidden_element([hidden, aria, display, visibility, style]: [Option<&[u8]>; 5]) -> Result<bool> {
    let aria = aria.map(literal_value).transpose()?;
    let display = display.map(literal_value).transpose()?;
    let visibility = visibility.map(literal_value).transpose()?;
    let rules = style
        .map(inline_visibility)
        .transpose()?
        .unwrap_or_default();
    Ok(hidden.is_some()
        || aria.is_some_and(|value| value.eq_ignore_ascii_case(b"true"))
        || rules.display.map_or_else(
            || display.is_some_and(|value| value.eq_ignore_ascii_case(b"none")),
            |(hidden, _)| hidden,
        )
        || rules.visibility.map_or_else(
            || visibility.is_some_and(|value| value.eq_ignore_ascii_case(b"hidden")),
            |(hidden, _)| hidden,
        ))
}

fn inline_visibility(value: &[u8]) -> Result<InlineVisibility> {
    const DISPLAYED: &[&[u8]] = &[
        b"block",
        b"inline",
        b"inline-block",
        b"flex",
        b"inline-flex",
        b"grid",
        b"inline-grid",
        b"table",
        b"list-item",
        b"contents",
    ];
    const VISIBLE: &[&[u8]] = &[b"visible"];
    let value = literal_value(value)?;
    if value.iter().any(|byte| b"'\"(){}".contains(byte)) {
        return Err(TextError::Unsupported);
    }
    let mut rules = InlineVisibility::default();
    for rule in value.split(|&byte| byte == b';') {
        let rule = rule.trim_ascii();
        if rule.is_empty() {
            continue;
        }
        let colon = rule
            .iter()
            .position(|&byte| byte == b':')
            .ok_or(TextError::Unsupported)?;
        let property = rule[..colon].trim_ascii();
        let (slot, hidden, visible) = if property.eq_ignore_ascii_case(b"display") {
            (&mut rules.display, b"none".as_slice(), DISPLAYED)
        } else if property.eq_ignore_ascii_case(b"visibility") {
            (&mut rules.visibility, b"hidden".as_slice(), VISIBLE)
        } else {
            continue;
        };
        let mut values = rule[colon + 1..].splitn(2, |&byte| byte == b'!');
        let value = values.next().unwrap_or_default().trim_ascii();
        let important = values.next().map(|suffix| suffix.trim_ascii());
        if important.is_some_and(|word| !word.eq_ignore_ascii_case(b"important")) {
            return Err(TextError::Unsupported);
        }
        let hides = value.eq_ignore_ascii_case(hidden);
        if !hides && !name_in(value, visible) {
            return Err(TextError::Unsupported);
        }
        let important = important.is_some();
        if important || slot.is_none_or(|(_, previous_important)| !previous_important) {
            *slot = Some((hides, important));
        }
    }
    Ok(rules)
}
