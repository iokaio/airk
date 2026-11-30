// SPDX-License-Identifier: Apache-2.0
//! Bind literal commands in witnessed Markdown fences to a named script.

use super::{
    Observation, Parser, ScanBudget,
    parser::{Catalog, safe_name},
};
use crate::service_runtime::agent_hooks::text::{self, LiveSpan, TextFormat};

const MAX_GUIDE_FACTS: usize = 8;

pub(super) struct Examples<'a> {
    pub(super) command_line: u32,
    pub(super) unsupported: Vec<(u32, &'a str)>,
    pub(super) truncated: bool,
}

fn command(line: &str, kind: Parser) -> Option<(String, impl Iterator<Item = &str>)> {
    if line.len() > 1024
        || !line.bytes().all(|b| {
            b.is_ascii_whitespace() || b.is_ascii_alphanumeric() || b"./\\-_=:+".contains(&b)
        })
    {
        return None;
    }
    let mut words = line.split_ascii_whitespace().peekable();
    let first = words.next()?;
    let path = match (kind, first.to_ascii_lowercase().as_str()) {
        (Parser::PowerShell, "pwsh" | "pwsh.exe" | "powershell" | "powershell.exe") => {
            if words
                .peek()
                .is_some_and(|word| word.eq_ignore_ascii_case("-NoProfile"))
            {
                words.next();
            }
            if !words.next()?.eq_ignore_ascii_case("-File") {
                return None;
            }
            words.next()?
        }
        (Parser::Argparse, "python" | "python3") | (Parser::Getopts, "sh" | "bash") => {
            words.next()?
        }
        // A compiled command name does not identify its Rust entry file.
        _ => return None,
    };
    let normalized = path.replace('\\', "/");
    let relative = normalized.strip_prefix("./").unwrap_or(&normalized);
    super::valid_history_path(relative).then(|| (relative.to_owned(), words))
}

fn flag_takes_value(arg: &str, kind: Parser, at_tag: &Catalog) -> Option<bool> {
    let (flag, value) = match kind {
        Parser::PowerShell => arg.split_once(':').unwrap_or((arg, "")),
        _ => arg.split_once('=').unwrap_or((arg, "")),
    };
    if !flag.starts_with('-') || !safe_name(flag) {
        return None;
    }
    Some(at_tag.get(&kind.key(flag))?.takes_value && value.is_empty())
}

fn unbound_flag<'a>(
    args: impl Iterator<Item = &'a str>,
    kind: Parser,
    at_tag: &Catalog,
    scan: &ScanBudget<'_>,
) -> Option<Option<&'a str>> {
    let mut words = scan.iter(args);
    while let Some(arg) = words.next() {
        let arg = arg.ok()?;
        if let Some(takes_value) = flag_takes_value(arg, kind, at_tag) {
            if takes_value {
                let _ = words.next().transpose().ok()?;
            }
            continue;
        }
        let candidate = arg.split(['=', ':']).next()?;
        // Stop at the first unknown option. Later words may be its arguments.
        return Some(
            (candidate.starts_with('-')
                && safe_name(candidate)
                && kind.excludes_name(at_tag, candidate))
            .then_some(candidate),
        );
    }
    Some(None)
}

/// Inclusive one-based line count, matching `text::live_spans`.
fn physical_lines(source: &str) -> usize {
    if source.is_empty() {
        return 1;
    }
    let newlines = source.bytes().filter(|byte| *byte == b'\n').count();
    if source.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    }
}

fn live_prose(spans: &[LiveSpan<'_>], line_no: usize, line: &str) -> bool {
    spans
        .binary_search_by_key(&line_no, |span| span.line)
        .is_ok_and(|at| spans[at].text.trim() == line.trim())
}

pub(super) fn inspect<'a>(
    text: &'a str,
    anchor: &Observation,
    script: &str,
    kind: Parser,
    at_tag: &Catalog,
    scan: &ScanBudget<'_>,
) -> Option<Examples<'a>> {
    let first = anchor.first_line?;
    let last = anchor.last_line?;
    let spans = text::live_spans(
        text.as_bytes(),
        1..=physical_lines(text),
        TextFormat::Markdown,
        scan,
    )
    .ok()?;
    let mut fence = None;
    let mut pending = None;
    // A heading stays in force across the blank lines before its example.
    let mut previous_live = false;
    for line in scan.iter(text.lines().enumerate().take(last as usize)) {
        let (zero, line) = line.ok()?;
        let number = zero as u32 + 1;
        let trimmed = line.trim_start();
        if let Some(&marker) = trimmed
            .as_bytes()
            .first()
            .filter(|&&b| matches!(b, b'\x60' | b'~'))
        {
            let width = trimmed.bytes().take_while(|&b| b == marker).count();
            if width >= 3 && line.len() - trimmed.len() <= 3 && !line.starts_with('\t') {
                let tail = trimmed[width..].trim();
                match fence {
                    None => {
                        let language = matches!(
                            (kind, tail),
                            (Parser::PowerShell, "powershell" | "pwsh" | "ps1")
                                | (
                                    Parser::Argparse | Parser::Getopts,
                                    "shell" | "sh" | "bash" | "console"
                                )
                        );
                        // An operative example follows live prose. Fences in hidden text are inert.
                        let admitted = language && previous_live && number >= first;
                        fence = Some((marker, width, admitted));
                    }
                    Some((open, needed, _))
                        if open == marker && width >= needed && tail.is_empty() =>
                    {
                        fence = None;
                        if let Some(complete) = pending.take() {
                            return Some(complete);
                        }
                    }
                    _ => {}
                }
                previous_live = false;
                continue;
            }
        }
        if !fence.is_some_and(|(_, _, eligible)| eligible) {
            if fence.is_none() && !trimmed.is_empty() {
                previous_live = live_prose(&spans, zero + 1, line);
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((path, args)) = command(trimmed, kind) else {
            // In particular, an unknown command may change the working directory.
            // A later matching relative spelling would then refer elsewhere.
            if let Some((_, _, eligible)) = &mut fence {
                *eligible = false;
            }
            pending = None;
            continue;
        };
        if path != script {
            continue;
        }
        let current = pending.get_or_insert_with(|| Examples {
            command_line: number,
            unsupported: Vec::new(),
            truncated: false,
        });
        if let Some(flag) = unbound_flag(args, kind, at_tag, scan)? {
            if current.unsupported.len() == MAX_GUIDE_FACTS {
                current.truncated = true;
            } else {
                current.unsupported.push((number, flag));
            }
        }
    }
    None
}
