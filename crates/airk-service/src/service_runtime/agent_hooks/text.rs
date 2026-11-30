// SPDX-License-Identifier: Apache-2.0
//! Bounded structural spans from the read's original physical lines.

mod csharp;
mod data;
mod html;
mod source;

use super::budget::{ByteChunks, ScanBudget, Stop};
use std::{ops::RangeInclusive, str};

const MAX_FILE_BYTES: usize = 256 * 1024;
const MAX_LINE_BYTES: usize = 1024;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy)]
#[allow(dead_code, reason = "Phase 6C installs the opt-in callers separately")]
pub(super) enum TextFormat {
    Markdown,
    YamlFrontMatter,
    TomlFrontMatter,
    Rust,
    CFamily,
    CSharp,
    Yaml,
    Toml,
    Json,
    Html,
    Svg,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct LiveSpan<'s> {
    pub(super) line: usize,
    pub(super) text: &'s str,
}

/// Languages for which the structural reader can return a closed, live fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FenceLanguage {
    Shell,
    PowerShell,
    Ps1,
    Bash,
}

impl FenceLanguage {
    fn parse(info: &str) -> Option<Self> {
        match info.trim() {
            "shell" => Some(Self::Shell),
            "powershell" => Some(Self::PowerShell),
            "ps1" => Some(Self::Ps1),
            "bash" => Some(Self::Bash),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OperandKind {
    Fence(FenceLanguage),
    RustString,
    RustChar,
    InlineCode,
    CSharpChar,
    CSharpString { verbatim: bool, interpolated: bool },
}

/// Original bytes of one operand. Rust literals include delimiters; fences,
/// inline code and C# string fragments contain only the body. Each fragment
/// of an interpolated string remains separate.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct OperandSpan<'s> {
    pub(super) line: usize,
    pub(super) text: &'s str,
    pub(super) kind: OperandKind,
}

pub(super) struct MarkupAttribute<'s> {
    pub(super) name: &'s str,
    pub(super) value: Option<&'s str>,
    pub(super) quoted: bool,
}

pub(super) struct MarkupSpan<'s> {
    pub(super) line: usize,
    pub(super) offset: usize,
    pub(super) name: &'s str,
    pub(super) depth: usize,
    pub(super) closing: bool,
    pub(super) empty: bool,
    pub(super) hidden: bool,
    pub(super) attributes: Vec<MarkupAttribute<'s>>,
}

#[derive(Default)]
pub(super) struct StructuralSpans<'s> {
    pub(super) live: Vec<LiveSpan<'s>>,
    pub(super) operands: Vec<OperandSpan<'s>>,
    pub(super) values: Vec<DataValueSpan<'s>>,
    pub(super) markup: Vec<MarkupSpan<'s>>,
    pub(super) markup_comments: bool,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum DataKey {
    Key(String),
    Index(usize),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct DataValueSpan<'s> {
    pub(super) path: Vec<DataKey>,
    pub(super) line: usize,
    pub(super) text: &'s str,
}

#[must_use = "an incomplete structural scan cannot supply live evidence"]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextError {
    Stop(Stop),
    Limit,
    Encoding,
    Unsupported,
    InvalidRange,
}

impl From<Stop> for TextError {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}

type Result<T> = std::result::Result<T, TextError>;

/// Scan from line one to establish context. Return original spans within the inclusive,
/// one-based range only, or an error for an incomplete scan.
pub(super) fn live_spans<'s>(
    bytes: &'s [u8],
    range: RangeInclusive<usize>,
    format: TextFormat,
    budget: &ScanBudget<'_>,
) -> Result<Vec<LiveSpan<'s>>> {
    if *range.start() == 0 || range.is_empty() {
        return Err(TextError::InvalidRange);
    }
    Ok(scan_spans(bytes, Some(range), format, budget, false)?.live)
}

/// Read the bounded file once and return typed operands separately from
/// live prose or code. Callers choose which operand grammar to accept.
#[allow(
    dead_code,
    reason = "Phase 6C adds case consumers after the shared reader"
)]
pub(super) fn structural_spans<'s>(
    bytes: &'s [u8],
    format: TextFormat,
    budget: &ScanBudget<'_>,
) -> Result<StructuralSpans<'s>> {
    scan_spans(bytes, None, format, budget, false)
}

/// Return live spans together with bounded, position-preserving markup operands.
pub(super) fn markup_spans<'s>(
    bytes: &'s [u8],
    format: TextFormat,
    budget: &ScanBudget<'_>,
) -> Result<StructuralSpans<'s>> {
    if !matches!(
        format,
        TextFormat::Markdown | TextFormat::Html | TextFormat::Svg
    ) {
        return Err(TextError::Unsupported);
    }
    scan_spans(bytes, None, format, budget, true)
}

// A projection keeps only live structural text, typed literals and physical
// line breaks, so a case lexer can preserve locations and argument shape.
pub(super) struct CodeProjection {
    text: String,
    operands: Vec<std::ops::Range<usize>>,
}

impl CodeProjection {
    pub(super) fn as_str(&self) -> &str {
        &self.text
    }

    /// Refuse if the case lexer took any bytes of a literal for code syntax.
    pub(super) fn is_structural(&self, token: &str) -> bool {
        let Some(range) = span_range(&self.text, token) else {
            return false;
        };
        let index = self.operands.partition_point(|operand| operand.end <= range.start);
        self.operands.get(index).is_none_or(|operand| range.end <= operand.start)
    }
}

pub(super) fn span_range(source: &str, span: &str) -> Option<std::ops::Range<usize>> {
    let start = span.as_ptr().addr().checked_sub(source.as_ptr().addr())?;
    let end = start.checked_add(span.len()).filter(|&end| end <= source.len())?;
    Some(start..end)
}

pub(super) fn code_projection(
    source: &str,
    format: TextFormat,
    budget: &ScanBudget<'_>,
) -> Option<CodeProjection> {
    if !matches!(format, TextFormat::Rust | TextFormat::CSharp) {
        return None;
    }
    let spans = structural_spans(source.as_bytes(), format, budget).ok()?;
    let mut code = vec![b' '; source.len()];
    // The original buffer supplies physical positions only. Content comes
    // exclusively from the reader's live and typed operand spans.
    for item in budget.iter(source.match_indices('\n')) {
        let (at, _) = item.ok()?;
        code[at] = b'\n';
    }
    for item in budget.iter(spans.live) {
        let span = item.ok()?;
        if matches!(format, TextFormat::CSharp) && span.text.contains("\\u") {
            return None;
        }
        code.get_mut(span_range(source, span.text)?)?
            .copy_from_slice(span.text.as_bytes());
    }
    let mut operands = Vec::with_capacity(spans.operands.len());
    for item in budget.iter(spans.operands) {
        let span = item.ok()?;
        let body = span_range(source, span.text)?;
        let range = match span.kind {
            OperandKind::RustString | OperandKind::RustChar | OperandKind::CSharpChar => body.clone(),
            OperandKind::CSharpString { verbatim, interpolated: false } => {
                let lead = if verbatim { b"@\"".as_slice() } else { b"\"".as_slice() };
                let start = body.start.checked_sub(lead.len())?;
                code.get_mut(start..body.start)?.copy_from_slice(lead);
                *code.get_mut(body.end)? = b'"';
                start..body.end + 1
            }
            _ => return None,
        };
        code.get_mut(body)?.copy_from_slice(span.text.as_bytes());
        operands.push(range);
    }
    Some(CodeProjection { text: String::from_utf8(code).ok()?, operands })
}

fn scan_spans<'s>(
    bytes: &'s [u8],
    range: Option<RangeInclusive<usize>>,
    format: TextFormat,
    budget: &ScanBudget<'_>,
    capture_markup: bool,
) -> Result<StructuralSpans<'s>> {
    let mut reader = Reader {
        bytes,
        range,
        chunks: budget.byte_chunks(bytes, MAX_FILE_BYTES)?,
        budget,
        at: 0,
        checked_to: 0,
        line: 1,
        line_start: 0,
        run: None,
        spans: StructuralSpans::default(),
        forbid_splices: matches!(format, TextFormat::CFamily),
        capture_markup,
    };
    match format {
        TextFormat::Markdown => reader.markdown(None)?,
        TextFormat::YamlFrontMatter => reader.markdown(Some("---"))?,
        TextFormat::TomlFrontMatter => reader.markdown(Some("+++"))?,
        TextFormat::Rust => reader.source(true)?,
        TextFormat::CFamily => reader.source(false)?,
        TextFormat::CSharp if reader.range.is_none() => reader.csharp()?,
        TextFormat::Yaml if reader.range.is_none() => reader.yaml()?,
        TextFormat::Toml if reader.range.is_none() => reader.toml()?,
        TextFormat::Json if reader.range.is_none() => reader.json()?,
        TextFormat::CSharp | TextFormat::Yaml | TextFormat::Toml | TextFormat::Json => {
            return Err(TextError::Unsupported);
        }
        TextFormat::Html => reader.html(false)?,
        TextFormat::Svg => reader.html(true)?,
    }
    reader.end_line()?;
    let lines = reader.line - usize::from(reader.at == reader.line_start && reader.line > 1);
    if reader.range.is_some_and(|range| *range.end() > lines) {
        return Err(TextError::InvalidRange);
    }
    reader.budget.checkpoint()?;
    Ok(reader.spans)
}

struct Reader<'s, 'b, 'a> {
    bytes: &'s [u8],
    range: Option<RangeInclusive<usize>>,
    budget: &'b ScanBudget<'a>,
    chunks: ByteChunks<'b, 'a, 's>,
    at: usize,
    checked_to: usize,
    line: usize,
    line_start: usize,
    run: Option<usize>,
    spans: StructuralSpans<'s>,
    forbid_splices: bool,
    capture_markup: bool,
}

impl<'s> Reader<'s, '_, '_> {
    fn rest(&self) -> &'s [u8] {
        &self.bytes[self.at..]
    }

    fn see(&self, prefix: &[u8]) -> bool {
        self.rest().starts_with(prefix)
    }

    fn take(&mut self, count: usize, live: bool) -> Result<()> {
        if count > self.rest().len() {
            return Err(TextError::Unsupported);
        }
        if !live {
            self.flush_span()?;
        }
        for _ in 0..count {
            if self.at == self.checked_to {
                let chunk = self.chunks.next().ok_or(TextError::Unsupported)??;
                self.checked_to += chunk.len();
            }
            let byte = self.bytes[self.at];
            if self.forbid_splices
                && [b"\\\n".as_slice(), b"\\\r\n", b"??/", b"\\u"]
                    .iter()
                    .any(|prefix| self.see(prefix))
            {
                return Err(TextError::Unsupported);
            }
            if byte == b'\n' {
                self.end_line()?;
                self.line += 1;
                self.line_start = self.at + 1;
            } else {
                if byte == 0 {
                    return Err(TextError::Encoding);
                }
                if self.at - self.line_start >= MAX_LINE_BYTES {
                    return Err(TextError::Limit);
                }
                if live
                    && self
                        .range
                        .as_ref()
                        .is_none_or(|range| range.contains(&self.line))
                {
                    self.run.get_or_insert(self.at);
                }
            }
            self.at += 1;
        }
        Ok(())
    }

    fn skip(&mut self, count: usize) -> Result<()> {
        self.take(count, false)
    }

    fn end_line(&mut self) -> Result<()> {
        self.budget.checkpoint()?;
        str::from_utf8(&self.bytes[self.line_start..self.at]).map_err(|_| TextError::Encoding)?;
        self.flush_span()
    }

    fn flush_span(&mut self) -> Result<()> {
        if let Some(start) = self.run.take() {
            self.budget.charge_matches(1)?;
            let text = str::from_utf8(&self.bytes[start..self.at])
                .map_err(|_| TextError::Encoding)?
                .trim_end_matches('\r');
            if !text.trim().is_empty() {
                self.spans.live.push(LiveSpan {
                    line: self.line,
                    text,
                });
            }
        }
        Ok(())
    }

    fn push_operand(&mut self, start: usize, line: usize, kind: OperandKind) -> Result<()> {
        if self.range.is_none() {
            self.budget.charge_matches(1)?;
            let text =
                str::from_utf8(&self.bytes[start..self.at]).map_err(|_| TextError::Encoding)?;
            self.spans.operands.push(OperandSpan { line, text, kind });
        }
        Ok(())
    }

    fn skip_through(&mut self, delimiter: &[u8]) -> Result<()> {
        while !self.rest().is_empty() {
            if self.see(delimiter) {
                return self.skip(delimiter.len());
            }
            self.skip(1)?;
        }
        Err(TextError::Unsupported)
    }

    /// Lookahead for Markdown block delimiters. It cannot look past one bounded physical line.
    fn physical_line(&self) -> Result<(&'s str, usize)> {
        self.budget.checkpoint()?;
        let prefix = &self.rest()[..self.rest().len().min(MAX_LINE_BYTES)];
        let mut end = prefix.iter().position(|&byte| byte == b'\n');
        if end.is_none()
            && let Some(&byte) = self.rest().get(prefix.len())
        {
            self.budget.checkpoint()?;
            if byte != b'\n' {
                return Err(TextError::Limit);
            }
            end = Some(prefix.len());
        }
        let len = end.unwrap_or(prefix.len());
        let text = str::from_utf8(&prefix[..len]).map_err(|_| TextError::Encoding)?;
        Ok((
            text.trim_end_matches('\r'),
            len + usize::from(end.is_some()),
        ))
    }

    fn front_matter(&mut self, required: Option<&str>) -> Result<()> {
        let (first, width) = self.physical_line()?;
        let opener = first
            .trim_start_matches('\u{feff}')
            .trim_end_matches([' ', '\t']);
        if required.is_some_and(|expected| expected != opener) {
            return Err(TextError::Unsupported);
        }
        if !matches!(opener, "---" | "+++") {
            return Ok(());
        }
        self.skip(width)?;
        while !self.rest().is_empty() {
            let (line, width) = self.physical_line()?;
            self.skip(width)?;
            let close = line.trim_end_matches([' ', '\t']);
            if close == opener || (opener == "---" && close == "...") {
                return Ok(());
            }
        }
        Err(TextError::Unsupported)
    }

    fn markdown(&mut self, front_matter: Option<&str>) -> Result<()> {
        self.front_matter(front_matter)?;
        let mut markup = html::Markup::default();
        let mut fence = None;
        let mut inline = None;
        let mut quoted = false;
        while let Some(&byte) = self.rest().first() {
            if inline.is_none() && !markup.hidden() && self.at == self.line_start {
                let (raw, width) = self.physical_line()?;
                let block = raw.trim_start_matches([' ', '\t']);
                let prefix = &raw[..raw.len() - block.len()];
                let indented = prefix.len() > 3 || prefix.contains('\t');
                if let Some((ch, len, indent, operand)) = fence {
                    if (indent..=indent + 3).contains(&prefix.len())
                        && !prefix.contains('\t')
                        && fence_run(block).is_some_and(|(c, n, suffix)| {
                            c == ch && n >= len && suffix.trim_end_matches([' ', '\t']).is_empty()
                        })
                    {
                        if let Some((start, line, language)) = operand {
                            self.push_operand(start, line, OperandKind::Fence(language))?;
                        }
                        fence = None;
                    }
                    self.skip(width)?;
                    continue;
                }
                let body = list_content(block, self.budget)?;
                if body.starts_with('>') {
                    quoted = !body.trim_start_matches('>').trim().is_empty();
                    self.skip(width)?;
                    continue;
                }
                if quoted && !block.trim().is_empty() {
                    return Err(TextError::Unsupported);
                }
                quoted = false;
                if indented || block.trim().is_empty() {
                    self.skip(width)?;
                    continue;
                }
                if let Some((ch, len, suffix)) = fence_run(body)
                    && (ch != b'`' || !suffix.contains('`'))
                {
                    let indent = if body.len() == block.len() {
                        0
                    } else {
                        raw.len() - body.len()
                    };
                    let operand = self
                        .range
                        .is_none()
                        .then(|| FenceLanguage::parse(suffix))
                        .flatten()
                        .map(|language| (self.at + width, self.line + 1, language));
                    fence = Some((ch, len, indent, operand));
                    self.skip(width)?;
                    continue;
                }
            }
            if inline.is_none() && markup.step(self)? {
                continue;
            }
            if byte == b'`' {
                let run = self.run_length(byte)?;
                match inline {
                    None => {
                        self.skip(run)?;
                        inline = Some((run, self.at, self.line));
                    }
                    Some((width, start, line)) if width == run => {
                        self.push_operand(start, line, OperandKind::InlineCode)?;
                        self.skip(run)?;
                        inline = None;
                    }
                    Some(_) => self.skip(run)?,
                }
            } else if inline.is_none()
                && byte == b'\\'
                && self.rest().get(1).is_some_and(u8::is_ascii_punctuation)
            {
                self.take(2, true)?;
            } else {
                self.take(1, inline.is_none())?;
            }
        }
        if inline.is_some() {
            return Err(TextError::Unsupported);
        }
        markup.finish()
    }

    fn run_length(&self, byte: u8) -> Result<usize> {
        self.budget.checkpoint()?;
        let len = self
            .rest()
            .iter()
            .take(MAX_LINE_BYTES)
            .take_while(|&&at| at == byte)
            .count();
        if len == MAX_LINE_BYTES && self.rest().get(len) == Some(&byte) {
            self.budget.checkpoint()?;
            Err(TextError::Limit)
        } else {
            Ok(len)
        }
    }

    fn html(&mut self, xml: bool) -> Result<()> {
        let mut markup = html::Markup::new(xml);
        while !self.rest().is_empty() {
            if !markup.step(self)? {
                self.take(1, true)?;
            }
        }
        markup.finish()
    }
}

fn fence_run(line: &str) -> Option<(u8, usize, &str)> {
    let first = *line.as_bytes().first()?;
    if !matches!(first, b'`' | b'~') {
        return None;
    }
    let len = line.bytes().take_while(|&byte| byte == first).count();
    (len >= 3).then(|| (first, len, &line[len..]))
}

fn list_content<'s>(mut line: &'s str, budget: &ScanBudget<'_>) -> Result<&'s str> {
    for _ in 0..MAX_DEPTH {
        let Some(body) = list_body(line) else {
            return Ok(line);
        };
        budget.charge_matches(1)?;
        line = body;
    }
    Err(TextError::Limit)
}

fn list_body(line: &str) -> Option<&str> {
    if let Some(body) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|prefix| line.strip_prefix(prefix))
    {
        return Some(body.trim_start_matches(' '));
    }
    let digits = line.bytes().take(4).take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) {
        return None;
    }
    line[digits..]
        .strip_prefix(['.', ')'])
        .and_then(|rest| rest.strip_prefix(' '))
        .map(|body| body.trim_start_matches(' '))
}

#[cfg(test)]
mod tests;
