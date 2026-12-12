// SPDX-License-Identifier: Apache-2.0
//! Opt-in, literal XML elements for build-file evidence. No entity or namespace expansion.

use super::data::MAX_VALUES;
use super::html::tag_bytes;
use super::{
    LiveSpan, MAX_DEPTH, Reader, Result, ScanBudget, TextError, XmlAttributeSpan, XmlElementSpan,
    XmlSegment,
};
use std::str;

const MAX_ATTRIBUTES: usize = 24;
const MAX_NAME: usize = 128;

struct Open {
    element: usize,
    children: usize,
}

impl<'s> Reader<'s, '_, '_> {
    pub(super) fn xml_elements(&mut self) -> Result<()> {
        let mut parents = Vec::<Open>::new();
        let mut path = Vec::new();
        if self.see(b"\xef\xbb\xbf") {
            self.skip(3)?;
        }
        if self.see(b"<?xml ") {
            declaration(tag_bytes(self)?, self.budget)?;
        }
        while let Some(&byte) = self.rest().first() {
            self.budget.charge_matches(1)?;
            if byte.is_ascii_whitespace() {
                self.skip(1)?;
            } else if self.see(b"<!--") {
                self.xml_comment()?;
            } else if self.see(b"</") {
                let tag = tag_bytes(self)?;
                let (name, rest) = name(&tag[1..])?;
                let segment: XmlSegment<'_> = path.pop().ok_or(TextError::Unsupported)?;
                if segment.name != name || !rest.trim_ascii().is_empty() {
                    return Err(TextError::Unsupported);
                }
                parents.pop().ok_or(TextError::Unsupported)?;
            } else if self.see(b"<!") || self.see(b"<?") {
                return Err(TextError::Unsupported);
            } else if self.see(b"<") {
                if path.len() == MAX_DEPTH || self.spans.elements.len() == MAX_VALUES {
                    return Err(TextError::Limit);
                }
                let child = if let Some(parent) = parents.last_mut() {
                    if self.spans.elements[parent.element].value.is_some() {
                        return Err(TextError::Unsupported);
                    }
                    let index = parent.children;
                    parent.children += 1;
                    index
                } else if self.spans.elements.is_empty() {
                    0
                } else {
                    return Err(TextError::Unsupported);
                };
                let line = self.line;
                let tag = tag_bytes(self)?;
                let (name, attrs) = name(tag)?;
                let (attributes, empty) = attributes(attrs, self.budget)?;
                path.push(XmlSegment { name, child });
                self.budget.charge_matches(path.len())?;
                let element = self.spans.elements.len();
                self.spans.elements.push(XmlElementSpan {
                    path: path.clone(),
                    line,
                    attributes,
                    value: None,
                });
                if empty {
                    path.pop();
                } else {
                    parents.push(Open {
                        element,
                        children: 0,
                    });
                }
            } else if let Some(open) = parents.last() {
                if open.children != 0 || self.spans.elements[open.element].value.is_some() {
                    return Err(TextError::Unsupported);
                }
                let span = self.xml_value()?;
                self.spans.elements[open.element].value = Some(span);
            } else {
                return Err(TextError::Unsupported);
            }
        }
        if !parents.is_empty() || self.spans.elements.is_empty() {
            return Err(TextError::Unsupported);
        }
        Ok(())
    }

    fn xml_comment(&mut self) -> Result<()> {
        self.skip(4)?;
        while !self.rest().is_empty() {
            if self.see(b"-->") {
                return self.skip(3);
            }
            if self.see(b"--") {
                return Err(TextError::Unsupported);
            }
            self.skip(1)?;
        }
        Err(TextError::Unsupported)
    }

    fn xml_value(&mut self) -> Result<LiveSpan<'s>> {
        let (start, line) = (self.at, self.line);
        while let Some(&byte) = self.rest().first() {
            if byte == b'<' {
                break;
            }
            if byte == b'&' || self.see(b"]]>") {
                return Err(TextError::Unsupported);
            }
            self.skip(1)?;
        }
        let text = str::from_utf8(&self.bytes[start..self.at])
            .map_err(|_| TextError::Encoding)?
            .trim_ascii_end();
        if text.contains(['\r', '\n']) {
            return Err(TextError::Unsupported);
        }
        Ok(LiveSpan { line, text })
    }
}

fn name(bytes: &[u8]) -> Result<(&str, &[u8])> {
    if !bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        return Err(TextError::Unsupported);
    }
    let len = bytes
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || b"_.-".contains(b))
        .count();
    if len > MAX_NAME {
        return Err(TextError::Limit);
    }
    Ok((
        str::from_utf8(&bytes[..len]).map_err(|_| TextError::Encoding)?,
        &bytes[len..],
    ))
}

fn declaration(tag: &[u8], scan: &ScanBudget<'_>) -> Result<()> {
    let attrs = tag
        .strip_prefix(b"?xml")
        .and_then(|rest| rest.strip_suffix(b"?"))
        .ok_or(TextError::Unsupported)?;
    let (attrs, empty) = attributes(attrs, scan)?;
    if empty
        || attrs
            .first()
            .is_none_or(|attr| attr.name != "version" || attr.text != "1.0")
    {
        return Err(TextError::Unsupported);
    }
    for attr in scan.iter(&attrs[1..]) {
        let XmlAttributeSpan { name, text } = attr?;
        let known = match *name {
            "encoding" => text.eq_ignore_ascii_case("utf-8"),
            "standalone" => matches!(*text, "yes" | "no"),
            _ => false,
        };
        if !known {
            return Err(TextError::Unsupported);
        }
    }
    Ok(())
}

fn attributes<'s>(
    mut raw: &'s [u8],
    scan: &ScanBudget<'_>,
) -> Result<(Vec<XmlAttributeSpan<'s>>, bool)> {
    let mut attrs = Vec::<XmlAttributeSpan<'s>>::new();
    loop {
        scan.charge_matches(1)?;
        let prior_len = raw.len();
        raw = raw.trim_ascii_start();
        if raw.is_empty() || raw == b"/" {
            return Ok((attrs, raw == b"/"));
        }
        if raw.len() == prior_len {
            return Err(TextError::Unsupported);
        }
        if attrs.len() == MAX_ATTRIBUTES {
            return Err(TextError::Limit);
        }
        let (name, tail) = name(raw)?;
        for attr in scan.iter(&attrs) {
            if attr?.name == name {
                return Err(TextError::Unsupported);
            }
        }
        let tail = tail
            .trim_ascii_start()
            .strip_prefix(b"=")
            .ok_or(TextError::Unsupported)?
            .trim_ascii_start();
        let &quote = tail
            .first()
            .filter(|&&byte| matches!(byte, b'\'' | b'"'))
            .ok_or(TextError::Unsupported)?;
        let mut end = None;
        for item in scan.iter(tail[1..].iter().copied().enumerate()) {
            let (index, byte) = item?;
            if byte == quote {
                end = Some(index + 1);
                break;
            }
            if matches!(byte, b'<' | b'&' | b'\r' | b'\n' | b'\t') {
                return Err(TextError::Unsupported);
            }
        }
        let end = end.ok_or(TextError::Unsupported)?;
        let text = str::from_utf8(&tail[1..end]).map_err(|_| TextError::Encoding)?;
        attrs.push(XmlAttributeSpan { name, text });
        raw = &tail[end + 1..];
    }
}
