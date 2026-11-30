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
//! The structural reader separates live Markdown from parsed tag operands. Unsupported visibility
//! or competing name attributes refuse. The hook reports markup and character counts only.
//!
//! Every delivery ends by saying that a rendered check is needed to confirm. Output holds guarded
//! paths, lines, attribute names, presence and lengths, never alt or label text, and never a
//! rendering result such as clipping or overlap. An SVG read with no embedding page, more than
//! four images on the returned lines, more than six candidate pages, or an unreadable or changed
//! file delivers nothing.

use super::budget::{Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::evidence::{Evidence, ReadLimits};
use super::measure_caption::{
    SEARCH_LIMIT, dir_of, indexed_pages, links, observed_lines, quoted_attribute, resolve,
    source_spans,
};
use super::render::{
    CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
};
use super::text::{MarkupSpan, StructuralSpans, TextFormat};
use super::{
    Context, HookReason, HookReply, Wording, admit_after_read, generated, read_within, tool_reply,
};
use airk_core::agent_assist::session::{TaskKind, TaskPayload};
use airk_core::agent_assist::{
    hook::{MAX_EVENT_PATHS, Observation},
    settings::AssistSettings,
    tools::FIND_SCHEMA,
};
use airk_core::identity::framed_digest;
use serde_json::{Map, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_IMAGES: usize = 4;
const MAX_PAGES: usize = 6;
const MAX_PAGE_MATCHES: usize = 64;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 2 + MAX_PAGES + MAX_IMAGES,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: 2 * 1024 * 1024,
};
const SCAN: ScanLimits = ScanLimits {
    matches: 64 * 1024,
    bytes: 2 * 1024 * 1024,
};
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

/// Count only a supported text operand, with no entity or escaped representation.
fn label_length(text: &str, scan: &ScanBudget<'_>) -> Option<usize> {
    let mut chars = 0;
    for ch in scan.iter(text.trim().chars()) {
        if matches!(ch.ok()?, '&' | '\\' | '<' | '>') {
            return None;
        }
        chars += 1;
    }
    Some(chars)
}

const ROLES: [&str; 4] = ["img", "graphics-document", "graphics-symbol", "figure"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Root {
    line: u32,
    role: Option<String>,
    label: Option<(u32, usize)>,
    labelledby: bool,
    title: Option<u32>,
    desc: Option<u32>,
}

fn svg_attribute<'a>(
    tag: &MarkupSpan<'a>,
    document: &str,
    name: &str,
    scan: &ScanBudget<'_>,
) -> Option<Option<(u32, &'a str)>> {
    for attr in scan.iter(&tag.attributes) {
        let attr = attr.ok()?;
        if attr.name.eq_ignore_ascii_case(name) {
            if !attr.quoted || attr.name != name {
                return None;
            }
            let offset = (attr.name.as_ptr() as usize).checked_sub(document.as_ptr() as usize)?;
            // Count newlines only between the two typed positions, without interpreting source.
            let mut line = u32::try_from(tag.line).ok()?;
            for byte in scan.iter(document.as_bytes().get(tag.offset..offset)?) {
                if *byte.ok()? == b'\n' {
                    line += 1;
                }
            }
            return Some(Some((line, attr.value?)));
        }
    }
    Some(None)
}

fn uncertain_svg(tag: &MarkupSpan<'_>, scan: &ScanBudget<'_>) -> Option<bool> {
    if tag.hidden || matches!(tag.name, "style" | "script") {
        return Some(true);
    }
    for attr in scan.iter(&tag.attributes) {
        let attr = attr.ok()?;
        if matches!(
            attr.name,
            "aria-hidden" | "style" | "class" | "visibility" | "display" | "opacity"
        ) || attr.name.starts_with("on")
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Inspect the selected root and its direct metadata children as parsed tag operands.
fn svg_at(
    document: &str,
    tags: &[MarkupSpan<'_>],
    index: usize,
    scan: &ScanBudget<'_>,
) -> Option<(Root, usize)> {
    let tag = tags.get(index)?;
    if tag.name != "svg" || tag.closing || uncertain_svg(tag, scan)? {
        return None;
    }
    if svg_attribute(tag, document, "xmlns", scan)?
        .is_some_and(|(_, value)| value != "http://www.w3.org/2000/svg")
    {
        return None;
    }
    let role = match svg_attribute(tag, document, "role", scan)? {
        Some((_, value)) if ROLES.contains(&value) => Some(value.to_owned()),
        Some(_) => return None,
        None => None,
    };
    let label = match svg_attribute(tag, document, "aria-label", scan)? {
        Some((line, value)) => Some((line, label_length(value, scan)?)),
        None => None,
    };
    let mut root = Root {
        line: u32::try_from(tag.line).ok()?,
        role,
        label,
        labelledby: svg_attribute(tag, document, "aria-labelledby", scan)?.is_some(),
        ..Root::default()
    };
    if tag.empty {
        return Some((root, index));
    }
    for child in scan.iter(tags.iter().enumerate().skip(index + 1)) {
        let (end, child) = child.ok()?;
        if child.depth == tag.depth {
            return (child.closing && child.name == "svg").then_some((root, end));
        }
        if child.depth <= tag.depth || uncertain_svg(child, scan)? || child.name == "svg" {
            return None;
        }
        if child.closing || child.depth != tag.depth + 1 {
            continue;
        }
        let slot = match child.name {
            "title" => &mut root.title,
            "desc" => &mut root.desc,
            _ => continue,
        };
        if slot.replace(u32::try_from(child.line).ok()?).is_some() {
            return None;
        }
    }
    None
}

fn svg_root(document: &str, scan: &ScanBudget<'_>) -> Option<Root> {
    let spans = source_spans(document, TextFormat::Svg, scan)?;
    let (root, end) = svg_at(document, &spans.markup, 0, scan)?;
    if end + 1 != spans.markup.len() {
        return None;
    }
    let first = spans.markup.first()?.offset;
    let last = spans.markup.get(end)?.offset;
    for span in scan.iter(spans.live) {
        let offset = (span.ok()?.text.as_ptr() as usize).checked_sub(document.as_ptr() as usize)?;
        if !(first..last).contains(&offset) {
            return None;
        }
    }
    Some(root)
}

#[derive(Debug, PartialEq, Eq)]
struct Embed {
    line: u32,
    markdown: bool,
    alt: Option<usize>,
    src: String,
}

#[derive(Default)]
struct Page {
    images: Vec<Embed>,
    inline: Option<Root>,
}

fn include_markdown_images(
    spans: &StructuralSpans<'_>,
    document: &str,
    page: &mut Page,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let mut tags = scan.iter(&spans.markup).peekable();
    let mut depth = 0;
    for span in scan.iter(&spans.live) {
        let span = span.ok()?;
        let offset = (span.text.as_ptr() as usize).checked_sub(document.as_ptr() as usize)?;
        loop {
            match tags.peek() {
                Some(Ok(tag)) if tag.offset < offset => {}
                Some(Err(_)) => return None,
                _ => break,
            }
            let tag = tags.next()?.ok()?;
            depth = tag.depth + usize::from(!tag.closing && !tag.empty);
        }
        if depth != 0 || !span.text.contains("![") {
            continue;
        }
        for link in scan.iter(links(span.text, scan)?) {
            let link = link.ok()?;
            if !link.image {
                continue;
            }
            if page.images.len() == MAX_PAGE_MATCHES || link.label.contains(['*', '_', '[', ']']) {
                return None;
            }
            let alt = label_length(link.label, scan)?;
            page.images.push(Embed {
                line: u32::try_from(span.line).ok()?,
                markdown: true,
                alt: (alt > 0).then_some(alt),
                src: link.target.to_owned(),
            });
        }
    }
    Some(())
}

fn html_image(tag: &MarkupSpan<'_>, scan: &ScanBudget<'_>) -> Option<Option<Embed>> {
    if tag.hidden {
        return None;
    }
    for attr in scan.iter(&tag.attributes) {
        let attr = attr.ok()?;
        if NAME_OVERRIDES
            .iter()
            .any(|name| attr.name.eq_ignore_ascii_case(name))
            || ["hidden", "aria-hidden", "srcset", "sizes"]
                .iter()
                .any(|name| attr.name.eq_ignore_ascii_case(name))
        {
            return None;
        }
    }
    let Some(src) = quoted_attribute(tag, "src", scan)? else {
        return Some(None);
    };
    let alt = match quoted_attribute(tag, "alt", scan)? {
        Some(alt) => Some(label_length(alt, scan)?).filter(|count| *count > 0),
        None => None,
    };
    Some(Some(Embed {
        line: u32::try_from(tag.line).ok()?,
        markdown: false,
        alt,
        src: src.to_owned(),
    }))
}

fn read_page(document: &str, path: &str, scan: &ScanBudget<'_>) -> Option<Page> {
    let markdown = is_prose(path);
    let format = if markdown {
        TextFormat::Markdown
    } else {
        TextFormat::Html
    };
    let spans = source_spans(document, format, scan)?;
    let mut page = Page::default();
    if markdown {
        include_markdown_images(&spans, document, &mut page, scan)?;
    }
    let mut inside_svg_through = None;
    for tag in scan.iter(spans.markup.iter().enumerate()) {
        let (index, tag) = tag.ok()?;
        if inside_svg_through.is_some_and(|end| index <= end) || tag.closing {
            continue;
        }
        match tag.name.to_ascii_lowercase().as_str() {
            "base" | "picture" | "source" | "style" | "script" | "title" | "textarea" | "xmp" => {
                return None;
            }
            "svg" if !tag.hidden => {
                if page.inline.is_some() {
                    return None;
                }
                let (root, end) = svg_at(document, &spans.markup, index, scan)?;
                if root.labelledby {
                    return None;
                }
                page.inline = Some(root);
                inside_svg_through = Some(end);
            }
            "img" => {
                if page.images.len() == MAX_PAGE_MATCHES {
                    return None;
                }
                if let Some(image) = html_image(tag, scan)? {
                    page.images.push(image);
                }
            }
            _ => {}
        }
    }
    page.images.sort_by_key(|image| image.line);
    Some(page)
}

struct Request<'a> {
    returned: &'a [Observation],
    pages: &'a [String],
    wording: Wording,
}

fn load(evidence: &mut Evidence<'_>, path: &str) -> Option<String> {
    evidence.load(path).ok()?
}

struct Image {
    page: String,
    embed: Embed,
    target: Option<String>,
    svg: Option<Root>,
}

fn relevant_read(returned: &[Observation]) -> Option<&Observation> {
    returned
        .iter()
        .take(MAX_EVENT_PATHS)
        .find(|item| (is_page(&item.path) || is_svg(&item.path)) && safe_path(&item.path))
}

fn local_image(page: &str, src: &str) -> Option<String> {
    if src.contains(|ch: char| ch.is_whitespace() || matches!(ch, '&' | '%' | '#' | '?')) {
        return None;
    }
    resolve(dir_of(page), src)
}

fn append_images(
    images: &mut Vec<Image>,
    page: &str,
    parsed: Page,
    observed: Option<&BTreeSet<u32>>,
    required_target: Option<&str>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    for embed in scan.iter(parsed.images) {
        let embed = embed.ok()?;
        if observed.is_some_and(|seen| !seen.contains(&embed.line)) {
            continue;
        }
        let target = local_image(page, &embed.src);
        if let Some(required) = required_target
            && target.as_deref() != Some(required)
        {
            continue;
        }
        if images.len() == MAX_IMAGES {
            return None;
        }
        images.push(Image {
            page: page.to_owned(),
            embed,
            target,
            svg: None,
        });
    }
    Some(())
}

fn prepare(root: &Path, request: &Request<'_>, scan: &ScanBudget<'_>) -> Option<VerifiedFact> {
    if request.returned.len() > MAX_EVENT_PATHS || request.pages.len() > MAX_PAGES {
        return None;
    }
    let mut evidence = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let read = relevant_read(request.returned)?.path.as_str();
    let text = load(&mut evidence, read)?;
    let seen = observed_lines(&text, read, request.returned, scan)?;
    let mut own = None;
    let mut inlined = None;
    let mut images = Vec::new();
    if is_svg(read) {
        let svg = svg_root(&text, scan)?;
        if !seen.contains(&svg.line) {
            return None;
        }
        own = Some(svg);
        for page in scan.iter(request.pages) {
            let page = page.ok()?;
            if !is_page(page) || !safe_path(page) || page == read {
                return None;
            }
            let body = load(&mut evidence, page)?;
            let parsed = read_page(&body, page, scan)?;
            append_images(&mut images, page, parsed, None, Some(read), scan)?;
        }
    } else {
        let mut page = read_page(&text, read, scan)?;
        inlined = page.inline.take().filter(|root| seen.contains(&root.line));
        append_images(&mut images, read, page, Some(&seen), None, scan)?;
    }
    let count = images.len() + usize::from(inlined.is_some());
    if count == 0 || count > MAX_IMAGES {
        return None;
    }
    for image in scan.iter(&mut images) {
        let image = image.ok()?;
        image.svg = match (&image.target, &own) {
            (Some(target), Some(svg)) if target == read => Some(svg.clone()),
            (Some(target), _) if is_svg(target) => {
                let body = load(&mut evidence, target)?;
                Some(svg_root(&body, scan)?)
            }
            _ => None,
        };
    }
    let fact = render(&request.wording, read, &images, inlined.as_ref())?;
    fact.finish(evidence.verify_cited(root)?)
}

fn count(text: &mut FactText, value: usize) -> Option<()> {
    let value = value.to_string();
    text.push(&render_token(TokenKind::Value, &value)?)
}

fn render(
    wording: &Wording,
    read: &str,
    images: &[Image],
    inlined: Option<&Root>,
) -> Option<FactText> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let at = |text: &mut FactText, path: &str, line: u32| -> Option<()> {
        let anchor = LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        };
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
        let Image {
            page,
            embed,
            target,
            svg,
        } = image;
        t.literal("\n- ")?;
        at(&mut t, page, embed.line)?;
        match (target, svg) {
            (Some(path), Some(_)) => {
                t.literal(" embeds ")?;
                t.push(&render_citation(path, None, style)?)?;
                t.literal(" as an image")?;
            }
            (Some(_), None) => t.literal(" embeds an image file")?,
            (None, _) => t.literal(" embeds an image with an unresolved local target")?,
        }
        t.literal(if embed.markdown {
            " (Markdown ![alt](src)); "
        } else {
            " (<img>); "
        })?;
        match embed.alt {
            Some(n) => {
                t.literal("alt text present, ")?;
                count(&mut t, n)?;
                t.literal(" characters.")?;
            }
            None => t.literal("alt text absent.")?,
        }
        if let (Some(root), Some(path)) = (svg, target) {
            t.literal("\n- For reference, ")?;
            root_facts(&mut t, root, path)?;
            t.literal(".")?;
        }
    }
    if let Some(root) = inlined {
        t.literal("\n- Inlined SVG: ")?;
        root_facts(&mut t, root, read)?;
        t.literal(".")?;
    }
    t.literal("\n- A rendered check is needed to confirm.")?;
    Some(t)
}

/// Whether this event may start a check: the switch, an open request and a page or SVG read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_rendered_accessibility && requested && relevant_read(returned).is_some()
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
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
            || !admitted(cx.s, slot.is_some(), returned)
        {
            return None;
        }
        slot?.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        super::budget::FALLBACK_RESERVE,
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let read = relevant_read(returned)?.path.clone();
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
        let Ok(Some(response)) = job
            .search(Box::pin(read_within(
                cx,
                index,
                "airk_find_code",
                arguments,
                remaining,
            )))
            .await
        else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        let Some(reply) = tool_reply(&response, FIND_SCHEMA) else {
            return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
        };
        Some(reply)
    } else {
        None
    };
    let (root_path, returned) = (PathBuf::from(root), returned.to_vec());
    let wording = cx.wording;
    let Ok(Some(fact)) = job
        .blocking(SCAN, move |scan| {
            let pages = match pages {
                Some(reply) => indexed_pages(reply, &read, MAX_PAGES, is_page, scan)?,
                None => Vec::new(),
            };
            let request = Request {
                returned: &returned,
                pages: &pages,
                wording,
            };
            prepare(&root_path, &request, scan)
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"rendered-accessibility/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("accessibility:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::Accessibility, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
