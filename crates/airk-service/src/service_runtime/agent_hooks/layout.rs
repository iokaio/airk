// SPDX-License-Identifier: Apache-2.0
//! The document layout and exception attachment that N34 (A33) and N3 (A40) share.
//!
//! The layout marks which lines are operative prose (outside code fences, comments, block quotes
//! and templates) and numbers each line's section and paragraph. Attachment then binds each
//! exception to its obligation or criterion: an exception on the item's own line belongs to it; one
//! that names identifiers belongs to the items with those identifiers; any other belongs to the
//! single item of its paragraph or, failing that, of its section. An exception that could belong
//! to several items belongs to none and the whole extraction refuses.

use super::budget::ScanBudget;
use super::definitions::heading;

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

pub(super) struct Layout<'a> {
    pub lines: Vec<&'a str>,
    pub meta: Vec<Meta>,
    /// The title of each section; section 0 is the text before any heading.
    pub titles: Vec<&'a str>,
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

/// A fence marker of at least three backticks or tildes: its character and length.
fn opens(line: &str) -> Option<(char, usize)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == mark).count();
    (length >= 3).then_some((mark, length))
}

fn closes(line: &str, mark: char, length: usize) -> bool {
    line.chars().all(|c| c == mark || c == ' ') && line.chars().take_while(|c| *c == mark).count() >= length
}

fn bullet(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let marked = line.starts_with(['-', '*', '+']) && (line.len() == 1 || line[1..].starts_with(' '));
    marked || line.starts_with('|') || (rest.len() < line.len() && (rest.starts_with(". ") || rest.starts_with(") ")))
}

pub(super) fn layout<'a>(
    text: &'a str,
    max_lines: usize,
    opens_block: fn(&str) -> bool,
    budget: &ScanBudget<'_>,
) -> Option<Layout<'a>> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > max_lines {
        return None;
    }
    let mut meta: Vec<Meta> = Vec::with_capacity(lines.len());
    let (mut section, mut block) = (0usize, 0usize);
    let mut titles: Vec<&str> = vec![""];
    let (mut fenced, mut comment): (Option<(char, usize)>, bool) = (None, false);
    for each in budget.iter(lines.iter()) {
        let line = each.ok()?.trim();
        let mut usable = false;
        if let Some((mark, length)) = fenced {
            if closes(line, mark, length) {
                fenced = None;
            }
        } else if comment {
            comment = !line.contains("-->");
        } else if let Some(fence) = opens(line) {
            fenced = Some(fence);
            block += 1;
        } else if line.starts_with("<!--") {
            comment = !line.contains("-->");
        } else if line.starts_with('>') || line.contains("{{") || line.contains("{%") || line.contains("<%") {
        } else if let Some((_, title)) = heading(line) {
            section += 1;
            block += 1;
            titles.push(title);
        } else if line.is_empty() {
            block += 1;
        } else {
            if bullet(line) || opens_block(line) {
                block += 1;
            }
            usable = true;
        }
        meta.push(Meta { usable, section, block });
    }
    Some(Layout { lines, meta, titles })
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
    lay: &Layout<'_>,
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
        let Some(at) = (number as usize).checked_sub(1).filter(|at| *at < lay.lines.len()) else {
            continue;
        };
        if !lay.meta[at].usable {
            continue;
        }
        let (line, sight) = (lay.lines[at], (rules.operative)(lay.lines[at]));
        let (section, block) = (lay.meta[at].section, lay.meta[at].block);
        if (rules.picks)(line, lay.titles[section]) {
            if found.len() >= max_items {
                return None;
            }
            let id = (rules.id)(line).or_else(|| (rules.id)(lay.titles[section]));
            found.push(Item { line: number, id, section, block, exceptions: Vec::new() });
            if (rules.exception)(&sight) {
                let last = found.len() - 1;
                found[last].exceptions.push(Note { line: number, expiry: (rules.expiry)(line) });
            }
        } else if (rules.exception)(&sight) {
            if pending.len() > max_items * max_exceptions {
                return None;
            }
            pending.push(Pending { line: number, section, block, named: (rules.named)(line), expiry: (rules.expiry)(line) });
        }
    }
    if found.is_empty() {
        return None;
    }
    for each in budget.iter(pending.iter()) {
        let note = each.ok()?;
        let owners: Vec<usize> = if note.named.is_empty() {
            let same = |select: &dyn Fn(&Item) -> bool| -> Vec<usize> {
                (0..found.len()).filter(|at| select(&found[*at])).collect()
            };
            let paragraph = same(&|o| o.block == note.block);
            if paragraph.is_empty() { same(&|o| o.section == note.section) } else { paragraph }
        } else {
            (0..found.len()).filter(|at| found[*at].id.as_ref().is_some_and(|id| note.named.contains(id))).collect()
        };
        if owners.len() > 1 && note.named.is_empty() {
            return None;
        }
        for at in owners {
            if found[at].exceptions.len() >= max_exceptions {
                return None;
            }
            found[at].exceptions.push(Note { line: note.line, expiry: note.expiry });
        }
    }
    for item in found.iter_mut() {
        item.exceptions.sort_by_key(|entry| entry.line);
    }
    Some(found)
}
