// SPDX-License-Identifier: Apache-2.0
//! Bind literal commands in witnessed Markdown fences to a named script.

use super::{
    Observation, Parser, ScanBudget,
    parser::{Catalog, safe_name},
};
use crate::service_runtime::agent_hooks::text::{
    FenceLanguage, OperandKind, TextFormat, structural_spans,
};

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
    let view = structural_spans(text.as_bytes(), TextFormat::Markdown, scan).ok()?;
    'fences: for operand in scan.iter(view.operands) {
        let operand = operand.ok()?;
        if !matches!(
            (kind, operand.kind),
            (
                Parser::PowerShell,
                OperandKind::Fence(FenceLanguage::PowerShell | FenceLanguage::Ps1)
            ) | (
                Parser::Argparse | Parser::Getopts,
                OperandKind::Fence(FenceLanguage::Shell | FenceLanguage::Bash)
            )
        ) {
            continue;
        }
        let body = u32::try_from(operand.line).ok()?;
        // The opening delimiter is one line before the first body line.
        if body <= first || body >= last {
            continue;
        }
        let mut pending = None;
        for entry in scan.iter(operand.text.lines().enumerate()) {
            let (offset, line) = entry.ok()?;
            let number = body.checked_add(u32::try_from(offset).ok()?)?;
            // Keep the complete body inside the read, with a line left for its closing delimiter.
            if number >= last {
                continue 'fences;
            }
            let line = line.trim_start();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((path, args)) = command(line, kind) else {
                // An unknown command may change the working directory for later relative paths.
                continue 'fences;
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
        if pending.is_some() {
            return pending;
        }
    }
    None
}
