// SPDX-License-Identifier: Apache-2.0
//! The document layout and exception attachment that N34 (A33) and N3 (A40) share.
//!
//! The layout holds each line's live text and numbers its section and paragraph. The shared
//! structural reader (`text.rs`) decides what is live: prose outside code fences, indented code,
//! comments, hidden markup and block quotes, with inline code kept between its backticks. Every
//! other byte is blanked, so the case rules only ever see live text at its original columns.
//! Template lines are excluded here. Attachment then binds each
//! exception to its obligation or criterion: an exception on the item's own line belongs to it; one
//! that names identifiers belongs to the items with those identifiers; any other belongs to the
//! single item of its paragraph or, failing that, of its section. An exception that could belong
//! to several items belongs to none and the whole extraction refuses.

use super::budget::ScanBudget;
use super::definitions::heading;
use super::text::{OperandKind, TextFormat, structural_spans};

pub(super) type Day = (u32, u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Expiry {
    Unstated,
    Dated(Day),
    Unclear { earliest: Option<Day> },
}

pub(super) struct Meta {
    pub usable: bool,
    pub section: usize,
    pub block: usize,
}

pub(super) struct Layout {
    /// The live text of each physical line, blanked outside live spans and inline code.
    pub lines: Vec<String>,
    pub meta: Vec<Meta>,
    /// The title of each section; section 0 is the text before any heading.
    pub titles: Vec<String>,
}

impl Layout {
    /// The live document: the live lines joined in their original order and numbering.
    pub(super) fn live_text(&self) -> String {
        self.lines.join("\n")
    }
}

pub(super) struct Note {
    pub line: u32,
    pub expiry: Expiry,
}

pub(super) struct Item {
    pub line: u32,
    pub id: Option<String>,
    pub section: usize,
    pub block: usize,
    pub exceptions: Vec<Note>,
}

/// What distinguishes one case's extraction from the other's.
pub(super) struct Rules {
    pub operative: fn(&str) -> String,
    pub picks: fn(&str, &str) -> bool,
    pub id: fn(&str) -> Option<String>,
    pub named: fn(&str) -> Vec<String>,
    pub exception: fn(&str) -> bool,
    pub expiry: fn(&str) -> Expiry,
}

fn bullet(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let marked =
        line.starts_with(['-', '*', '+']) && (line.len() == 1 || line[1..].starts_with(' '));
    marked
        || line.starts_with('|')
        || (rest.len() < line.len() && (rest.starts_with(". ") || rest.starts_with(") ")))
}

/// The live text of every physical line of `text`, each as long as its line. A live span is copied
/// at its own columns; inline code is copied with its backtick delimiters; every other byte is a
/// space. `None` when the structural scan is incomplete or a span falls outside its line.
fn live_lines(text: &str, budget: &ScanBudget<'_>) -> Option<Vec<String>> {
    let spans = structural_spans(text.as_bytes(), TextFormat::Markdown, budget).ok()?;
    let base = text.as_ptr() as usize;
    let mut lines: Vec<(usize, &str)> = Vec::new();
    for each in budget.iter(text.split_inclusive('\n')) {
        let raw = each.ok()?;
        let line = raw
            .strip_suffix('\n')
            .map_or(raw, |line| line.strip_suffix('\r').unwrap_or(line));
        lines.push((line.as_ptr() as usize - base, line));
    }
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(lines.len());
    for each in budget.iter(lines.iter()) {
        out.push(vec![b' '; each.ok()?.1.len()]);
    }
    // The columns `[from, to)` of a span's text on its one-based line, widened over backticks.
    let place = |line: usize, span: &str, backticks: bool| -> Option<(usize, usize, usize)> {
        let at = line.checked_sub(1)?;
        let (start, whole) = *lines.get(at)?;
        let mut from = (span.as_ptr() as usize).checked_sub(base + start)?;
        let mut to = from
            .checked_add(span.len())
            .filter(|to| *to <= whole.len())?;
        if backticks {
            let bytes = whole.as_bytes();
            while from > 0 && bytes[from - 1] == b'`' {
                from -= 1;
            }
            while to < bytes.len() && bytes[to] == b'`' {
                to += 1;
            }
        }
        Some((at, from, to))
    };
    let inline = spans
        .operands
        .iter()
        .filter(|operand| operand.kind == OperandKind::InlineCode);
    let kept = spans
        .live
        .iter()
        .map(|span| (span.line, span.text, false))
        .chain(inline.map(|code| (code.line, code.text, true)));
    for each in budget.iter(kept) {
        let (line, span, backticks) = each.ok()?;
        let (at, from, to) = place(line, span, backticks)?;
        out[at][from..to].copy_from_slice(&lines[at].1.as_bytes()[from..to]);
    }
    let mut live = Vec::with_capacity(out.len());
    for each in budget.iter(out) {
        live.push(String::from_utf8(each.ok()?).ok()?);
    }
    Some(live)
}

pub(super) fn layout(
    text: &str,
    max_lines: usize,
    opens_block: fn(&str) -> bool,
    budget: &ScanBudget<'_>,
) -> Option<Layout> {
    let mut count = 0usize;
    for each in budget.iter(text.lines()) {
        each.ok()?;
        count += 1;
        if count > max_lines {
            return None;
        }
    }
    let lines = if count == 0 {
        Vec::new()
    } else {
        live_lines(text, budget)?
    };
    if lines.len() != count {
        return None;
    }
    let mut meta: Vec<Meta> = Vec::with_capacity(lines.len());
    let (mut section, mut block) = (0usize, 0usize);
    let mut titles: Vec<String> = vec![String::new()];
    let mut hidden_run = false;
    for each in budget.iter(text.lines().zip(&lines)) {
        let (raw, live) = each.ok()?;
        let line = live.trim();
        let mut usable = false;
        // A non-blank line with no live text is hidden material.
        let hidden = line.is_empty() && !raw.trim().is_empty();
        if hidden {
            // Hidden material separates the prose around it into different paragraphs.
            if !hidden_run {
                block += 1;
            }
        } else if line.contains("{{") || line.contains("{%") || line.contains("<%") {
        } else if let Some((_, title)) = heading(line) {
            section += 1;
            block += 1;
            titles.push(title.to_owned());
        } else if line.is_empty() {
            block += 1;
        } else {
            if bullet(line) || opens_block(line) {
                block += 1;
            }
            usable = true;
        }
        hidden_run = hidden;
        meta.push(Meta {
            usable,
            section,
            block,
        });
    }
    Some(Layout {
        lines,
        meta,
        titles,
    })
}

struct Pending {
    line: u32,
    section: usize,
    block: usize,
    named: Vec<String>,
    expiry: Expiry,
}

/// The items of the returned span with their exceptions. `None` when a bound is exceeded, the
/// work stops, or an exception could belong to several items.
pub(super) fn collect(
    lay: &Layout,
    span: &std::collections::BTreeSet<u32>,
    rules: &Rules,
    max_items: usize,
    max_exceptions: usize,
    budget: &ScanBudget<'_>,
) -> Option<Vec<Item>> {
    let mut found: Vec<Item> = Vec::new();
    let mut pending: Vec<Pending> = Vec::new();
    for each in budget.iter(span.iter()) {
        let number = *each.ok()?;
        let Some(at) = (number as usize)
            .checked_sub(1)
            .filter(|at| *at < lay.lines.len())
        else {
            continue;
        };
        if !lay.meta[at].usable {
            continue;
        }
        let line = lay.lines[at].as_str();
        let sight = (rules.operative)(line);
        let (section, block) = (lay.meta[at].section, lay.meta[at].block);
        let title = lay.titles[section].as_str();
        if (rules.picks)(line, title) {
            if found.len() >= max_items {
                return None;
            }
            let id = (rules.id)(line).or_else(|| (rules.id)(title));
            found.push(Item {
                line: number,
                id,
                section,
                block,
                exceptions: Vec::new(),
            });
            if (rules.exception)(&sight) {
                let last = found.len() - 1;
                found[last].exceptions.push(Note {
                    line: number,
                    expiry: (rules.expiry)(line),
                });
            }
        } else if (rules.exception)(&sight) {
            if pending.len() > max_items * max_exceptions {
                return None;
            }
            pending.push(Pending {
                line: number,
                section,
                block,
                named: (rules.named)(line),
                expiry: (rules.expiry)(line),
            });
        }
    }
    if found.is_empty() {
        return None;
    }
    for each in budget.iter(pending.iter()) {
        let note = each.ok()?;
        // Each owner lookup rescans the items, so every rescan is charged.
        let same = |select: &dyn Fn(&Item) -> bool| -> Option<Vec<usize>> {
            let mut owners = Vec::new();
            for at in budget.iter(0..found.len()) {
                let at = at.ok()?;
                if select(&found[at]) {
                    owners.push(at);
                }
            }
            Some(owners)
        };
        let owners: Vec<usize> = if note.named.is_empty() {
            let paragraph = same(&|o| o.block == note.block)?;
            if paragraph.is_empty() {
                same(&|o| o.section == note.section)?
            } else {
                paragraph
            }
        } else {
            same(&|o| o.id.as_ref().is_some_and(|id| note.named.contains(id)))?
        };
        if owners.len() > 1 && note.named.is_empty() {
            return None;
        }
        for at in owners {
            if found[at].exceptions.len() >= max_exceptions {
                return None;
            }
            found[at].exceptions.push(Note {
                line: note.line,
                expiry: note.expiry,
            });
        }
    }
    for item in found.iter_mut() {
        item.exceptions.sort_by_key(|entry| entry.line);
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service_runtime::agent_hooks::budget::{ScanLimits, StopToken};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn live_lines_blank_inert_markup_and_keep_visible_content_in_place() {
        let source =
            "# Real\n<del>\n# Retired\nRead `old`.\n</del>\n<details>\nRead `new`.\n</details>";
        let cancelled = AtomicBool::new(false);
        let budget = ScanBudget::new(
            StopToken::new(&cancelled, None),
            ScanLimits {
                matches: 1000,
                bytes: 4096,
            },
        );

        let lines = live_lines(source, &budget).unwrap();
        assert_eq!(
            lines,
            [
                "# Real",
                "     ",
                "         ",
                "           ",
                "      ",
                "         ",
                "Read `new`.",
                "          ",
            ]
        );
    }
}
