// SPDX-License-Identifier: Apache-2.0
//! Bounded recognizers for the supported Markdown navigation syntax.

use super::ScanBudget;
use std::collections::{BTreeMap, BTreeSet};

const MAX_LINES: usize = 2048;
const MAX_LINE_BYTES: usize = 8192;
const MAX_HREF_BYTES: usize = 320;
const MAX_SLUG_BYTES: usize = 160;

struct Line {
    number: u32,
    commented: bool,
    quoted: bool,
    /// Comment-free text. Heading slugs include the contents of inline code.
    text: String,
    /// Text outside code spans and comments, for links and explicit anchors.
    visible: String,
}

pub(super) struct Page {
    lines: Vec<Line>,
}

fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let marker = *rest.as_bytes().first()?;
    if !matches!(marker, b'\x60' | b'~') {
        return None;
    }
    let count = rest.bytes().take_while(|&b| b == marker).count();
    (count >= 3).then(|| (marker, count, rest[count..].trim()))
}

fn end_of_code_span(mut tail: &str, length: usize, scan: &ScanBudget<'_>) -> Option<usize> {
    let original = tail.len();
    while let Some(at) = tail.find('\x60') {
        scan.token().checkpoint().ok()?;
        let run = tail[at..].bytes().take_while(|&b| b == b'\x60').count();
        tail = &tail[at + run..];
        if run == length {
            return Some(original - tail.len());
        }
    }
    None
}

fn lex_line(
    number: u32,
    mut line: &str,
    comment: &mut bool,
    quoted: bool,
    scan: &ScanBudget<'_>,
) -> Option<Line> {
    let mut commented = *comment;
    let mut text = String::new();
    let mut visible = String::new();
    while !line.is_empty() {
        scan.token().checkpoint().ok()?;
        if *comment {
            let Some((_, rest)) = line.split_once("-->") else {
                break;
            };
            line = rest;
            *comment = false;
        }
        let Some(at) = line.find(['\x60', '<']) else {
            text.push_str(line);
            visible.push_str(line);
            break;
        };
        text.push_str(&line[..at]);
        visible.push_str(&line[..at]);
        line = &line[at..];
        if let Some(rest) = line.strip_prefix("<!--") {
            commented = true;
            *comment = true;
            line = rest;
            text.push(' ');
            visible.push(' ');
        } else if line.starts_with('\x60') {
            let run = line.bytes().take_while(|&b| b == b'\x60').count();
            let end = run + end_of_code_span(&line[run..], run, scan)?;
            text.push_str(&line[..end]);
            visible.push(' ');
            line = &line[end..];
        } else {
            text.push('<');
            visible.push('<');
            line = &line[1..];
        }
    }
    Some(Line {
        number,
        commented,
        quoted,
        text,
        visible,
    })
}

impl Page {
    pub(super) fn parse(body: &str, scan: &ScanBudget<'_>) -> Option<Self> {
        let body = body.trim_start_matches('\u{feff}');
        if matches!(body.lines().next().map(str::trim), Some("---" | "+++")) {
            return None;
        }
        let mut lines = Vec::new();
        let mut open = None;
        let mut comment = false;
        let mut quoted = false;
        for (offset, line) in scan.iter(body.lines()).enumerate() {
            let line = line.ok()?;
            if offset >= MAX_LINES || line.len() > MAX_LINE_BYTES {
                return None;
            }
            let marker = fence(line);
            if let Some((closing, minimum)) = open {
                if marker.is_some_and(|(ch, count, rest)| {
                    ch == closing && count >= minimum && rest.is_empty()
                }) {
                    open = None;
                }
                continue;
            }
            if !comment
                && let Some((marker, count, rest)) = marker
                && (marker == b'~' || !rest.contains('\x60'))
            {
                open = Some((marker, count));
                continue;
            }
            // A paragraph can continue a block quote without a leading marker.
            if line.trim().is_empty() {
                quoted = false;
            } else if line.trim_start().starts_with('>') {
                quoted = true;
            }
            lines.push(lex_line(
                (offset + 1) as u32,
                line,
                &mut comment,
                quoted,
                scan,
            )?);
        }
        (open.is_none() && !comment).then_some(Self { lines })
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = (&u32, &str)> {
        self.lines
            .iter()
            .filter(|line| !line.quoted && !line.commented)
            .map(|line| (&line.number, line.visible.as_str()))
    }

    /// Markdown inside raw HTML can have different link semantics.
    pub(super) fn can_contain_links(&self, scan: &ScanBudget<'_>) -> Option<bool> {
        for line in scan.iter(&self.lines) {
            let line = line.ok()?;
            if line
                .visible
                .match_indices('<')
                .any(|(at, _)| tag_name(&line.visible[at + 1..]).is_some())
            {
                return Some(false);
            }
        }
        Some(true)
    }

    pub(super) fn anchors(&self, scan: &ScanBudget<'_>) -> Option<BTreeSet<String>> {
        let mut headings = BTreeSet::new();
        let mut sequence = BTreeMap::new();
        let mut aliases = BTreeSet::new();
        for line in scan.iter(&self.lines) {
            let line = line.ok()?;
            let content = line.text.trim();
            if is_setext(content) || container_heading(content) {
                return None;
            }
            if let Some(title) = heading(content) {
                if line.commented
                    || line.quoted
                    || line.text.len() - line.text.trim_start().len() > 3
                {
                    return None;
                }
                scan.charge_matches(1).ok()?;
                let base = slug(title)?;
                let number = sequence.entry(base.clone()).or_insert(0_u32);
                let mut candidate = base.clone();
                while headings.contains(&candidate) {
                    scan.charge_matches(1).ok()?;
                    *number += 1;
                    candidate = format!("{base}-{number}");
                }
                headings.insert(candidate);
            }
            explicit_anchors(&line.visible, &mut aliases, scan)?;
        }
        headings.extend(aliases);
        Some(headings)
    }
}

fn is_setext(line: &str) -> bool {
    !line.is_empty() && (line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-'))
}

fn heading(line: &str) -> Option<&str> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    let title = &line[hashes..];
    if !(1..=6).contains(&hashes) || !title.starts_with([' ', '\t']) {
        return None;
    }
    let title = title.trim();
    let closing = title.trim_end_matches('#');
    Some(if closing.ends_with([' ', '\t']) {
        closing.trim_end()
    } else {
        title
    })
}

fn container_heading(line: &str) -> bool {
    let mut tail = line;
    while let Some(rest) = tail.strip_prefix('>') {
        tail = rest.trim_start();
    }
    if tail != line && (heading(tail).is_some() || is_setext(tail)) {
        return true;
    }
    let item = tail.split_once(' ').filter(|(marker, _)| {
        matches!(*marker, "-" | "+" | "*")
            || marker.strip_suffix(['.', ')']).is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            })
    });
    item.is_some_and(|(_, title)| heading(title.trim_start()).is_some())
}

fn slug(title: &str) -> Option<String> {
    if title.len() > MAX_SLUG_BYTES {
        return None;
    }
    let mut slug = String::with_capacity(title.len());
    for (index, part) in title.split('\x60').enumerate() {
        if index % 2 == 1 && (part.is_empty() || part != part.trim()) {
            return None;
        }
        for byte in part.bytes() {
            match byte {
                b'a'..=b'z' | b'0'..=b'9' | b'-' => slug.push(char::from(byte)),
                b'A'..=b'Z' => slug.push(char::from(byte.to_ascii_lowercase())),
                b' ' => slug.push('-'),
                b'.' | b',' | b':' | b'\'' | b'(' | b')' => {}
                // More complex inline markup or a non-ASCII slug needs the renderer.
                _ => return None,
            }
        }
    }
    Some(slug)
}

fn tag_name(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('/').unwrap_or(text);
    if !text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let len = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
        .count();
    let rest = &text[len..];
    (rest.is_empty() || rest.starts_with([' ', '\t', '>', '/'])).then_some((&text[..len], rest))
}

/// Return the attributes of a same-line tag. Quotes delimit attribute values.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, ch) in text.char_indices() {
        if let Some(open) = quote {
            if open == ch {
                quote = None;
            }
        } else if matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(at);
        }
    }
    None
}

fn attribute(mut attrs: &str) -> Option<(&str, Option<&str>, &str)> {
    attrs = attrs.trim_start();
    let len = attrs
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(b))
        .count();
    if len == 0 {
        return None;
    }
    let name = &attrs[..len];
    let tail = attrs[len..].trim_start();
    let Some(value) = tail.strip_prefix('=') else {
        return Some((name, None, tail));
    };
    let value = value.trim_start();
    if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        let (value, rest) = value[1..].split_once(quote)?;
        return Some((name, Some(value), rest));
    }
    let end = value.find(char::is_whitespace).unwrap_or(value.len());
    (end > 0).then(|| (name, Some(&value[..end]), &value[end..]))
}

fn explicit_anchors(
    mut line: &str,
    out: &mut BTreeSet<String>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    while let Some((_, after)) = line.split_once('<') {
        scan.token().checkpoint().ok()?;
        line = after;
        let Some((tag, rest)) = tag_name(after) else {
            continue;
        };
        let end = end_of_tag(rest)?;
        line = &rest[end + 1..];
        if ["script", "style", "pre", "iframe"]
            .iter()
            .any(|name| tag.eq_ignore_ascii_case(name))
        {
            return None;
        }
        let mut attributes = rest[..end].trim();
        while !attributes.is_empty() && attributes != "/" {
            scan.token().checkpoint().ok()?;
            let (name, value, tail) = attribute(attributes)?;
            attributes = tail;
            if tag.eq_ignore_ascii_case("meta")
                && name.eq_ignore_ascii_case("http-equiv")
                && value.is_some_and(|value| value.eq_ignore_ascii_case("refresh"))
            {
                return None;
            }
            if name.eq_ignore_ascii_case("id")
                || (tag.eq_ignore_ascii_case("a") && name.eq_ignore_ascii_case("name"))
            {
                let value = value?;
                if value.len() > MAX_SLUG_BYTES || value.contains('&') {
                    return None;
                }
                scan.charge_matches(1).ok()?;
                out.insert(value.to_owned());
            }
        }
    }
    Some(())
}

pub(super) fn ordinary_link_line(line: &str) -> bool {
    let content = line.trim_start_matches(' ');
    line.len() - content.len() < 4
        && !content.starts_with(['>', '\t'])
        && !line.contains('\\')
        && !(content.starts_with('[')
            && content
                .split_once(']')
                .is_some_and(|(_, tail)| tail.starts_with(':')))
}

pub(super) fn links<'a>(mut text: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<&'a str>> {
    let mut links = Vec::new();
    while let Some((before, start)) = text.split_once('[') {
        scan.token().checkpoint().ok()?;
        text = start;
        let Some(end) = start.find(['[', ']']) else {
            break;
        };
        if !start[end..].starts_with(']') {
            continue;
        }
        if end == 0 {
            continue;
        }
        let rest = &start[end + 1..];
        let Some(dest) = rest.strip_prefix('(') else {
            continue;
        };
        let Some((href, tail)) = dest.split_once(')') else {
            continue;
        };
        text = tail;
        if before.ends_with('!') || !href.contains('#') {
            continue;
        }
        if href.len() > MAX_HREF_BYTES
            || href
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || b"<>()".contains(&byte))
        {
            return None;
        }
        scan.charge_matches(1).ok()?;
        links.push(href);
    }
    Some(links)
}
