// SPDX-License-Identifier: Apache-2.0
//! N39, decision A54: what an image's accessible name depends on, before an accessibility finding.
//!
//! The hook cannot render, so it reports only the evidence a rendering depends on. After an
//! explicit accessibility review and a completed read:
//!
//! - of a Markdown or HTML file, each image the returned lines embed (`![alt](src)` or
//!   `<img src alt>`, including an `<img>` tag that spans lines) is reported with its embedding
//!   form, whether alt text is present and its length; an embedded SVG inside the worktree is read
//!   with the rooted reader for its root `role`, `aria-label`, `aria-labelledby` and its direct
//!   `<title>` and `<desc>` children. An `<svg>` written in the page itself is reported as inlined.
//! - of an SVG, its root is reported, and the Markdown or HTML files that a text search of the
//!   index returns for its file name and that embed exactly that file are reported as above.
//!
//! Markup in HTML comments, fenced code and inline code spans is not markup. Tags are parsed with
//! quoted attribute values, and an unterminated tag refuses. An `<img>` that also carries
//! `aria-label`, `aria-labelledby`, `title` or `role`, and an inlined SVG with `aria-labelledby`,
//! refuse, because the accessible name could then come from somewhere the hook cannot verify.
//! Otherwise an `<img>` takes its accessible name from alt and the SVG's own `aria-label` is not
//! exposed there, and an inlined SVG's `aria-label` is the accessible name.
//!
//! Every delivery ends by saying that a rendered check is needed to confirm. Output holds guarded
//! paths, lines, attribute names, presence and lengths, never alt or label text, and never a
//! rendering result such as clipping or overlap. An SVG read with no embedding page, more than
//! four images on the returned lines, more than six candidate pages, or an unreadable or changed
//! file delivers nothing.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::measure_caption::{complete_reply, dir_of, resolve};
use super::render::{CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token};
use super::{Context, HookReason, HookReply, Wording, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings, tools::FIND_SCHEMA};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_IMAGES: usize = 4;
const MAX_PAGES: usize = 6;
const SEARCH_LIMIT: usize = 32;
/// Lines the root `<svg ...>` tag may span.
const ROOT_LINES: usize = 64;
/// Tags inspected inside one SVG root while looking for its direct children and its end.
const MAX_TAGS: usize = 4096;
const READ_LIMITS: ReadLimits =
    ReadLimits { files: 2 + MAX_PAGES + MAX_IMAGES, file_bytes: MAX_DOC_BYTES, total_bytes: 2 * 1024 * 1024 };
const SCAN: ScanLimits = ScanLimits { matches: 64 * 1024, bytes: 2 * 1024 * 1024 };
/// Attributes on an `<img>` that can supply or replace its accessible name.
const NAME_OVERRIDES: [&str; 4] = ["aria-label", "aria-labelledby", "title", "role"];

fn is_svg(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg")
}

fn is_html(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

fn is_page(path: &str) -> bool {
    is_prose(path) || is_html(path)
}

/// Characters of a text value, for reporting its length without quoting it.
fn length(text: &str) -> usize {
    text.trim().chars().count()
}

fn blank(text: &str) -> String {
    text.chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect()
}

/// The fence a line opens: its character and length.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let first = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = trimmed.chars().take_while(|c| *c == first).count();
    (count >= 3).then_some((first, count))
}

/// One Markdown line with its inline code spans blanked. A span closes only on a backtick run of
/// exactly the opener's length; an unmatched run makes the markup context unknown (`None`).
fn mask_spans(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            let next = line[i..].find('`').map_or(line.len(), |at| i + at);
            out.push_str(&line[i..next]);
            i = next;
            continue;
        }
        let run = bytes[i..].iter().take_while(|b| **b == b'`').count();
        let mut j = i + run;
        let close = loop {
            let Some(at) = line[j..].find('`') else { break None };
            let start = j + at;
            let len = bytes[start..].iter().take_while(|b| **b == b'`').count();
            if len == run {
                break Some(start + len);
            }
            j = start + len;
        };
        let end = close?;
        out.push_str(&blank(&line[i..end]));
        i = end;
    }
    Some(out)
}

/// `text` with HTML comments, and for Markdown fenced code (closed by the opener's character and
/// at least its length) and inline code spans, replaced by spaces. Line breaks are preserved, so
/// line numbers still apply. `None` when a code span is unmatched.
fn mask(text: &str, markdown: bool) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut comment = false;
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        if markdown && !comment {
            match (fence, fence_of(line)) {
                (None, Some(open)) => {
                    fence = Some(open);
                    out.push_str(&blank(line));
                    continue;
                }
                (Some((c, n)), Some((close, m))) if close == c && m >= n && line.trim().chars().all(|x| x == c) => {
                    fence = None;
                    out.push_str(&blank(line));
                    continue;
                }
                (Some(_), _) => {
                    out.push_str(&blank(line));
                    continue;
                }
                (None, None) => {}
            }
        }
        let spanned = if markdown && !comment { mask_spans(line)? } else { line.to_owned() };
        let mut rest = spanned.as_str();
        while !rest.is_empty() {
            if comment {
                match rest.find("-->") {
                    Some(end) => {
                        out.push_str(&blank(&rest[..end + 3]));
                        rest = &rest[end + 3..];
                        comment = false;
                    }
                    None => {
                        out.push_str(&blank(rest));
                        rest = "";
                    }
                }
            } else if let Some(open) = rest.find("<!--") {
                out.push_str(&rest[..open]);
                out.push_str("    ");
                rest = &rest[open + 4..];
                comment = true;
            } else {
                out.push_str(rest);
                rest = "";
            }
        }
    }
    Some(out)
}

/// Page markup whose rendering the hook cannot establish: inert or alternative content, a base
/// URL, image selection, or hiding anywhere on the page.
fn unsupported_page(masked: &str) -> bool {
    let compact: String = masked.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'')).collect();
    ["<template", "<noscript", "<script", "<textarea", "<xmp", "<style", "<base", "<picture", "<source", "srcset=", "aria-hidden", "display:none", "visibility:hidden"]
        .iter()
        .any(|marker| compact.contains(marker))
        || masked.to_ascii_lowercase().split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).any(|w| w == "hidden")
}

/// Roles an SVG root may report; anything else refuses.
const ROLES: [&str; 4] = ["img", "graphics-document", "graphics-symbol", "figure"];

/// One parsed tag: its name, attributes with their byte offsets, and where it ends.
#[derive(Debug)]
struct Tag {
    name: String,
    closing: bool,
    self_closing: bool,
    attributes: Vec<(String, String, usize)>,
    end: usize,
}

impl Tag {
    fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)).map(|(_, v, _)| v.as_str())
    }
}

/// The tag starting at `start` (a `<`), with quoted attribute values. `None` for an
/// unterminated or malformed tag.
fn tag_at(text: &str, start: usize) -> Option<Tag> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b':' | b'-' | b'_')) {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name = text[name_start..i].to_ascii_lowercase();
    let mut attributes = Vec::new();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        match bytes.get(i)? {
            b'>' => return Some(Tag { name, closing, self_closing: false, attributes, end: i + 1 }),
            b'/' if bytes.get(i + 1) == Some(&b'>') => {
                return Some(Tag { name, closing, self_closing: true, attributes, end: i + 2 });
            }
            _ => {}
        }
        let attr_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'=' | b'>' | b'/' | b'"' | b'\'') {
            i += 1;
        }
        if i == attr_start {
            return None;
        }
        let attr = text[attr_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            match *bytes.get(i)? {
                quote @ (b'"' | b'\'') => {
                    let close = text[i + 1..].find(quote as char)? + i + 1;
                    value = text[i + 1..close].to_owned();
                    i = close + 1;
                }
                _ => {
                    let from = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                        i += 1;
                    }
                    value = text[from..i].to_owned();
                }
            }
        }
        attributes.push((attr, value, attr_start));
    }
}

/// Line starts of one text, built once, so each offset maps to its line in logarithmic time.
struct LineIndex(Vec<usize>);

impl LineIndex {
    fn new(text: &str) -> Self {
        Self(text.match_indices('\n').map(|(at, _)| at).collect())
    }

    /// 1-based line of a byte offset.
    fn at(&self, offset: usize) -> u32 {
        self.0.partition_point(|&newline| newline < offset) as u32 + 1
    }
}

/// Image and SVG matches one page may hold before the scan refuses.
const MAX_PAGE_MATCHES: usize = 64;

/// Byte offset where 1-based `line` starts.
fn line_start(text: &str, line: u32) -> usize {
    if line <= 1 {
        return 0;
    }
    text.match_indices('\n').nth(line as usize - 2).map_or(text.len(), |(at, _)| at + 1)
}

fn opens(text: &str, at: usize, name: &str) -> bool {
    text[at..].starts_with(name) && text.as_bytes().get(at + name.len()).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Root {
    line: u32,
    role: Option<String>,
    label: Option<(u32, usize)>,
    labelledby: bool,
    title: Option<u32>,
    desc: Option<u32>,
}

/// The first `<svg` root at or after 1-based line `from` of masked `text`, its direct `<title>`
/// and `<desc>` children, and the end of its element. `None` when any part cannot be parsed.
fn svg_root(text: &str, from: u32, scan: &ScanBudget<'_>) -> Option<Root> {
    let begin = line_start(text, from);
    let start = text[begin..].match_indices("<svg").map(|(at, _)| begin + at).find(|&at| opens(text, at, "<svg"))?;
    let lines = LineIndex::new(text);
    let tag = tag_at(text, start)?;
    let line = lines.at(start);
    if (lines.at(tag.end) - line) as usize >= ROOT_LINES || tag.closing {
        return None;
    }
    // A hidden root or a presentational role has no accessible name to report.
    if tag.get("aria-hidden").is_some() || tag.get("hidden").is_some() || tag.get("style").is_some_and(hides) {
        return None;
    }
    let role = match tag.get("role") {
        Some(role) if ROLES.contains(&role.trim().to_ascii_lowercase().as_str()) => Some(role.trim().to_ascii_lowercase()),
        Some(_) => return None,
        None => None,
    };
    let label = tag.get("aria-label").map(|value| {
        let at = tag.attributes.iter().find(|(n, ..)| n == "aria-label").map_or(start, |(_, _, at)| *at);
        (lines.at(at), length(value))
    });
    let mut root = Root { line, role, label, labelledby: tag.get("aria-labelledby").is_some(), title: None, desc: None };
    if tag.self_closing {
        return Some(root);
    }
    let mut depth = 1usize;
    let mut at = tag.end;
    for item in scan.iter(0..MAX_TAGS) {
        item.ok()?;
        let next = text[at..].find('<')? + at;
        let child = tag_at(text, next)?;
        at = child.end;
        if child.closing {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return (child.name == "svg").then_some(root);
            }
            continue;
        }
        if depth == 1 && child.name == "title" && root.title.is_none() {
            root.title = Some(lines.at(next));
        }
        if depth == 1 && child.name == "desc" && root.desc.is_none() {
            root.desc = Some(lines.at(next));
        }
        if !child.self_closing {
            depth += 1;
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
struct Embed {
    line: u32,
    markdown: bool,
    alt: Option<usize>,
    src: String,
}

/// A style value that hides its element.
fn hides(style: &str) -> bool {
    let compact: String = style.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("display:none") || compact.contains("visibility:hidden")
}

/// Images embedded in masked page text: `![alt](src)` and `<img ...>` (a tag may span lines).
/// Each match is charged and the scan stops at the first match over the page bound. `Err` when
/// an `<img>` is unterminated, hidden, or carries an attribute that can replace its name.
fn embeds(masked: &str, scan: &ScanBudget<'_>) -> Result<Vec<Embed>, ()> {
    let lines = LineIndex::new(masked);
    let mut out = Vec::new();
    let charge = |out: &Vec<Embed>| {
        if out.len() >= MAX_PAGE_MATCHES {
            return Err(());
        }
        scan.charge_matches(1).map_err(|_| ())
    };
    let mut from = 0;
    while let Some(found) = masked[from..].find("![") {
        let at = from + found;
        let body = &masked[at + 2..];
        let Some(close) = body.find("](") else { break };
        let alt = &body[..close];
        if alt.contains('\n') {
            from = at + 2;
            continue;
        }
        let after = &body[close + 2..];
        let Some(end) = after.find(')') else { break };
        let src = after[..end].split_whitespace().next().unwrap_or("").to_owned();
        charge(&out)?;
        out.push(Embed { line: lines.at(at), markdown: true, alt: Some(length(alt)).filter(|n| *n > 0), src });
        from = at + 2 + close + 2 + end;
    }
    let mut from = 0;
    while let Some(found) = masked[from..].find("<img") {
        let at = from + found;
        if !opens(masked, at, "<img") {
            from = at + 4;
            continue;
        }
        let tag = tag_at(masked, at).ok_or(())?;
        if NAME_OVERRIDES.iter().any(|name| tag.get(name).is_some())
            || ["hidden", "aria-hidden", "srcset", "sizes"].iter().any(|name| tag.get(name).is_some())
            || tag.get("style").is_some_and(hides)
        {
            return Err(());
        }
        if let Some(src) = tag.get("src") {
            charge(&out)?;
            out.push(Embed {
                line: lines.at(at),
                markdown: false,
                alt: tag.get("alt").map(length).filter(|n| *n > 0),
                src: src.to_owned(),
            });
        }
        from = tag.end;
    }
    out.sort_by_key(|embed| embed.line);
    Ok(out)
}

/// Starts of `<svg` roots in masked page text, as 1-based lines; `Err` over the page bound.
fn inline_roots(masked: &str, scan: &ScanBudget<'_>) -> Result<Vec<u32>, ()> {
    let lines = LineIndex::new(masked);
    let mut out = Vec::new();
    for (at, _) in masked.match_indices("<svg").filter(|(at, _)| opens(masked, *at, "<svg")) {
        if out.len() >= MAX_PAGE_MATCHES {
            return Err(());
        }
        scan.charge_matches(1).map_err(|_| ())?;
        out.push(lines.at(at));
    }
    Ok(out)
}

struct Request<'a> {
    returned: &'a [Observation],
    pages: &'a [String],
    wording: Wording,
}

fn load(evidence: &mut Evidence<'_>, scan: &ScanBudget<'_>, path: &str) -> Option<String> {
    let text = evidence.load(path).ok()??;
    scan.charge_bytes(text.len()).ok()?;
    Some(text)
}

struct Image {
    page: String,
    embed: Embed,
    target: Option<String>,
    svg: Option<Root>,
}

fn prepare(root: &Path, request: &Request<'_>, scan: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let returned = request.returned;
    let read = returned.iter().find(|o| (is_page(&o.path) || is_svg(&o.path)) && safe_path(&o.path))?.path.clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == read).cloned().collect();
    let text = load(&mut evidence, scan, &read)?;
    let seen: BTreeSet<u32> = generated::observed_lines(&text, &observed)?;

    // Pages and their masked text, with the read SVG's own root when the read is an SVG.
    let mut pages: Vec<(String, String)> = Vec::new();
    let mut own: Option<Root> = None;
    if is_svg(&read) {
        let root = svg_root(&mask(&text, false)?, 1, scan)?;
        if !seen.contains(&root.line) {
            return None;
        }
        own = Some(root);
        if request.pages.len() > MAX_PAGES {
            return None;
        }
        for page in request.pages {
            if !is_page(page) || !safe_path(page) || *page == read {
                continue;
            }
            let body = load(&mut evidence, scan, page)?;
            let masked = mask(&body, is_prose(page))?;
            if unsupported_page(&masked) {
                return None;
            }
            let names_it = embeds(&masked, scan).ok()?.iter().any(|e| resolve(dir_of(page), &e.src).as_deref() == Some(read.as_str()));
            if names_it {
                pages.push((page.clone(), masked));
            }
        }
        if pages.is_empty() {
            return None;
        }
    } else {
        let masked = mask(&text, is_prose(&read))?;
        if unsupported_page(&masked) {
            return None;
        }
        pages.push((read.clone(), masked));
    }

    let mut images: Vec<Image> = Vec::new();
    let mut inlined: Option<Root> = None;
    for (page, masked) in &pages {
        let on_read = *page == read;
        for embed in embeds(masked, scan).ok()? {
            if on_read && !seen.contains(&embed.line) {
                continue;
            }
            let target = resolve(dir_of(page), &embed.src);
            if is_svg(&read) && target.as_deref() != Some(read.as_str()) {
                continue;
            }
            images.push(Image { page: page.clone(), embed, target, svg: None });
        }
        if on_read && !is_svg(&read) {
            let roots: Vec<u32> = inline_roots(masked, scan).ok()?.into_iter().filter(|line| seen.contains(line)).collect();
            match roots.as_slice() {
                [] => {}
                [line] => {
                    let root = svg_root(masked, *line, scan)?;
                    if root.labelledby {
                        return None;
                    }
                    inlined = Some(root);
                }
                _ => return None,
            }
        }
    }
    if images.len() + usize::from(inlined.is_some()) > MAX_IMAGES || (images.is_empty() && inlined.is_none()) {
        return None;
    }
    for image in &mut images {
        image.svg = match (&image.target, &own) {
            (Some(target), Some(root)) if *target == read => Some(root.clone()),
            (Some(target), _) if is_svg(target) => {
                let body = load(&mut evidence, scan, target)?;
                Some(svg_root(&mask(&body, false)?, 1, scan)?)
            }
            _ => None,
        };
    }
    let fact = render(&request.wording, &read, &images, inlined.as_ref())?;
    fact.finish(evidence.verify_cited(root)?)
}

fn count(text: &mut FactText, value: usize) -> Option<()> {
    let value = value.to_string();
    text.push(&render_token(TokenKind::Value, &value)?)
}

fn render(wording: &Wording, read: &str, images: &[Image], inlined: Option<&Root>) -> Option<FactText> {
    let style = if wording.wiki { CitationStyle::Wiki } else { CitationStyle::Code };
    let at = |text: &mut FactText, path: &str, line: u32| -> Option<()> {
        let anchor = LineAnchor { first: u64::from(line), through: None, outside: false };
        text.push(&render_citation(path, Some(anchor), style)?)
    };
    let root_facts = |t: &mut FactText, root: &Root, path: &str| -> Option<()> {
        t.literal("the SVG root at ")?;
        at(t, path, root.line)?;
        t.literal(" has ")?;
        match &root.role {
            Some(role) => {
                t.literal("role ")?;
                t.push(&render_token(TokenKind::Value, role)?)?;
            }
            None => t.literal("no role")?,
        }
        match root.label {
            Some((line, n)) => {
                t.literal(", aria-label at ")?;
                at(t, path, line)?;
                t.literal(" (")?;
                count(t, n)?;
                t.literal(" characters)")?;
            }
            None => t.literal(", no aria-label")?,
        }
        if root.labelledby {
            t.literal(", aria-labelledby")?;
        }
        match root.title {
            Some(line) => {
                t.literal(", <title> at ")?;
                at(t, path, line)?;
            }
            None => t.literal(", no <title>")?,
        }
        match root.desc {
            Some(line) => {
                t.literal(", <desc> at ")?;
                at(t, path, line)?;
            }
            None => t.literal(", no <desc>")?,
        }
        Some(())
    };
    let mut t = FactText::new(wording.max_bytes);
    t.literal("Accessibility evidence")?;
    if wording.prefix {
        t.literal(" (AIRK, read from the working folder)")?;
    }
    t.literal(", from source only:")?;
    for image in images {
        let Image { page, embed, target, svg } = image;
        t.literal("\n- ")?;
        at(&mut t, page, embed.line)?;
        match (target, svg) {
            (Some(path), Some(_)) => {
                t.literal(" embeds ")?;
                t.push(&render_citation(path, None, style)?)?;
                t.literal(" as an image")?;
            }
            (Some(_), None) => t.literal(" embeds an image file")?,
            (None, _) => t.literal(" embeds a file outside the worktree or a remote URL as an image")?,
        }
        t.literal(if embed.markdown { " (Markdown ![alt](src)); " } else { " (<img>); " })?;
        match embed.alt {
            Some(n) => {
                t.literal("alt text present, ")?;
                count(&mut t, n)?;
                t.literal(" characters.")?;
            }
            None => t.literal("alt text absent.")?,
        }
        match (svg, target) {
            (Some(root), Some(path)) => {
                t.literal("\n- Embedded as <img>: ")?;
                if embed.alt.is_some() {
                    t.literal("the accessible name comes from alt at ")?;
                    at(&mut t, page, embed.line)?;
                } else {
                    t.literal("alt at ")?;
                    at(&mut t, page, embed.line)?;
                    t.literal(" is absent, so it has no accessible name from alt")?;
                }
                if let Some((line, _)) = root.label {
                    t.literal("; the SVG's aria-label at ")?;
                    at(&mut t, path, line)?;
                    t.literal(" is not exposed when embedded as an image")?;
                }
                t.literal(".\n- For reference, ")?;
                root_facts(&mut t, root, path)?;
                t.literal(".")?;
            }
            _ => {
                t.literal("\n- Embedded as <img>: ")?;
                if embed.alt.is_some() {
                    t.literal("the accessible name comes from alt at ")?;
                    at(&mut t, page, embed.line)?;
                    t.literal(".")?;
                } else {
                    t.literal("alt at ")?;
                    at(&mut t, page, embed.line)?;
                    t.literal(" is absent.")?;
                }
            }
        }
    }
    if let Some(root) = inlined {
        match root.label {
            Some((line, _)) => {
                t.literal("\n- Inlined SVG: aria-label at ")?;
                at(&mut t, read, line)?;
                t.literal(" is the accessible name.")?;
            }
            None => {
                t.literal("\n- Inlined SVG at ")?;
                at(&mut t, read, root.line)?;
                t.literal(" has no aria-label.")?;
            }
        }
        t.literal("\n- For reference, ")?;
        root_facts(&mut t, root, read)?;
        t.literal(".")?;
    }
    t.literal("\n- A rendered check is needed to confirm.")?;
    Some(t)
}

/// The Markdown or HTML files, other than the one read, that a text search of the index returned.
/// No hit is dropped; too many refuse later.
fn indexed_pages(reply: &Value, read: &str) -> Option<Vec<String>> {
    if !complete_reply(reply) {
        return None;
    }
    let mut found: Vec<String> = Vec::new();
    for path in reply
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("path")?.as_str())
    {
        if path != read && is_page(path) && safe_path(path) && !found.iter().any(|known| known == path) {
            found.push(path.to_owned());
        }
    }
    Some(found)
}

/// Whether this event may start a check: the switch, an open request and a page or SVG read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_rendered_accessibility
        && requested
        && returned.iter().any(|o| (is_page(&o.path) || is_svg(&o.path)) && safe_path(&o.path))
}

/// Keep N39's search and scan future off the shared hook dispatcher's stack (the C4 pattern).
#[inline(never)]
pub(in crate::service_runtime::agent_hooks) fn after_read<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    root: &'a str,
    returned: &'a [Observation],
    deadline: Instant,
) -> impl std::future::Future<Output = Option<anyhow::Result<HookReply>>> + 'a {
    Box::pin(resolve_after_read(cx, index, root, returned, deadline))
}

async fn resolve_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::Accessibility, root)
            .filter(|slot| *slot.payload == TaskPayload::Accessibility);
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, slot.is_some(), returned) {
            return None;
        }
        slot?.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, super::budget::FALLBACK_RESERVE) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let read = returned.iter().find(|o| (is_page(&o.path) || is_svg(&o.path)) && safe_path(&o.path))?.path.clone();
    // An SVG's embedding pages: those the index returns for its file name.
    let pages = if is_svg(&read) {
        let name = read.rsplit('/').next().unwrap_or(&read).to_owned();
        let mut arguments = Map::new();
        arguments.insert("query".into(), json!(name));
        arguments.insert("kind".into(), json!("text"));
        arguments.insert("limit".into(), json!(SEARCH_LIMIT));
        if let Some(profile) = &cx.profile {
            arguments.insert("assist_profile".into(), json!(profile));
        }
        arguments.insert("assist_hook".into(), json!(false));
        let remaining = cutoff.saturating_duration_since(Instant::now());
        let Ok(Some(response)) = job.search(Box::pin(read_within(cx, index, "airk_find_code", arguments, remaining))).await else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        let Some(pages) = indexed_pages(&reply, &read) else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        pages
    } else {
        Vec::new()
    };
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |scan| {
            let request = Request { returned: &returned, pages: &pages, wording };
            prepare(&root_path, &request, scan)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"rendered-accessibility/2",
        &[index.as_bytes(), fact.root().as_os_str().as_encoded_bytes(), fact.text().as_bytes()],
    );
    let id = format!("accessibility:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions.task_slot(cx.key, TaskKind::Accessibility, root).is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late { HookReply::nothing(HookReason::NothingToAdd) } else { reply }))
}

#[cfg(test)]
mod tests;
