// SPDX-License-Identifier: Apache-2.0
//! Color terminal cells for the Workbench shell, regions, selected passages and composer.
use super::{Region, Screen, Theme, fit, layout::wrapped, width};
use crate::cli::workbench::{chat::live::search::SearchPage, record_text::safe};
use std::fmt::Write;

// Each semantic color has a dark and a light value from the accepted terminal mocks.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Color(u32, u32);

impl Color {
    fn rgb(self, theme: Theme) -> u32 {
        match theme {
            Theme::Dark => self.0,
            Theme::Light => self.1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Ink(Color, Color, u8);
const CANVAS: Color = Color(0x111b25, 0xf2f4f8);
const PANEL: Color = Color(0x162633, 0xffffff);
const HEADER: Color = Color(0x18273a, 0xe5eef5);
const FOOTER: Color = Color(0x1d2d3d, 0xe5eef5);
const TEXT: Color = Color(0xe5eef5, 0x172c32);
const MUTED: Color = Color(0xa0b3c2, 0x465d63);
const RULE: Color = Color(0x638093, 0x637d85);
const ACTIVE: Color = Color(0xd6cfff, 0x5143b1);
const ACTIVE_FILL: Color = Color(0x382d63, 0xefedff);
const GREEN: Color = Color(0x98dec1, 0x006f60);
const GREEN_FILL: Color = Color(0x193d35, 0xddf2e8);
const BLUE: Color = Color(0xa4cfff, 0x315c83);
const AMBER: Color = Color(0xffd68c, 0x80541b);
const AMBER_FILL: Color = Color(0x433219, 0xfff0cd);
const BLUE_FILL: Color = Color(0x233a53, 0xe5eef5);
const NORMAL: Ink = Ink(TEXT, PANEL, 0);
const DIM: Ink = Ink(MUTED, PANEL, 0);
const EDGE: Ink = Ink(RULE, PANEL, 0);
const GOOD: Ink = Ink(GREEN, GREEN_FILL, 1);
const WARN: Ink = Ink(AMBER, AMBER_FILL, 1);
const TAB: Ink = Ink(ACTIVE, ACTIVE_FILL, 1);

impl Ink {
    fn emit(self, out: &mut String, theme: Theme) {
        let Self(fg, bg, attr) = self;
        let (f, b) = (fg.rgb(theme), bg.rgb(theme));
        let _ = write!(
            out,
            "\x1b[0;{attr};38;2;{};{};{};48;2;{};{};{}m",
            f >> 16,
            (f >> 8) & 255,
            f & 255,
            b >> 16,
            (b >> 8) & 255,
            b & 255
        );
    }
}

#[derive(Clone, Copy)]
struct Cell(Option<char>, Ink);

struct Row(Vec<Cell>);

impl Row {
    fn new(cols: usize, ink: Ink) -> Self {
        Self(vec![Cell(Some(' '), ink); cols])
    }

    fn put(&mut self, start: usize, text: &str, ink: Ink, end: usize) -> usize {
        let end = end.min(self.0.len());
        let mut x = start;
        for ch in safe(text, false).chars() {
            let n = if matches!(ch, '▌' | '›' | '┌' | '┐' | '└' | '┘' | '├' | '┤') {
                1
            } else {
                width(ch)
            };
            if x + n > end {
                break;
            }
            self.0[x] = Cell(Some(ch), ink);
            if n == 2 {
                self.0[x + 1] = Cell(None, ink);
            }
            x += n;
        }
        x
    }

    fn text(&mut self, x: usize, text: &str, ink: Ink) -> usize {
        self.put(x, text, ink, self.0.len())
    }

    fn badge(&mut self, x: usize, text: &str, ink: Ink) -> usize {
        self.text(x, &format!(" {text} "), ink) + 1
    }

    fn place(&mut self, x: usize, another: &Self) {
        let n = another.0.len().min(self.0.len().saturating_sub(x));
        self.0[x..x + n].copy_from_slice(&another.0[..n]);
    }

    fn emit(&self, out: &mut String, last: &mut Option<Ink>, theme: Theme) {
        for Cell(glyph, ink) in &self.0 {
            if let Some(ch) = glyph {
                if last.as_ref() != Some(ink) {
                    ink.emit(out, theme);
                    *last = Some(*ink);
                }
                out.push(*ch);
            }
        }
    }
}

fn box_row(cols: usize, fill: Ink) -> Row {
    let mut row = Row::new(cols, fill);
    row.text(0, "│", EDGE);
    row.text(cols - 1, "│", EDGE);
    row
}

fn rule(cols: usize, left: char, right: char, title: &str) -> Row {
    let mut row = Row::new(cols, EDGE);
    row.text(0, &format!("{left}{}{right}", "─".repeat(cols - 2)), EDGE);
    if !title.is_empty() {
        row.put(2, &format!(" {title} "), Ink(TEXT, PANEL, 1), cols - 2);
    }
    row
}

fn region(region: &Region<'_>, cols: usize, coverage: Option<(bool, bool)>) -> Vec<Row> {
    let short;
    let title = if let Some(id) = region.label.strip_prefix("Evidence ")
        && id.len() == 32
        && id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        short = format!("Evidence {:.8}", id);
        &short
    } else {
        region.label
    };
    let mut rows = vec![rule(cols, '┌', '┐', title)];
    let content = region.text.trim_end_matches('\n');
    if let Some((partial, truncated)) = coverage {
        let (label, ink) = if partial {
            ("PARTIAL COVERAGE", WARN)
        } else {
            ("COMPLETE", GOOD)
        };
        let mut row = box_row(cols, NORMAL);
        let x = row.badge(2, label, ink);
        if truncated {
            row.badge(x, "TRUNCATED", WARN);
        }
        rows.push(row);
    }
    for text in wrapped(content, cols.saturating_sub(4)) {
        if coverage.is_some() && matches!(text.as_str(), "Partial coverage" | "Results truncated") {
            continue;
        }
        let selected = text.starts_with("> ");
        let fill = if selected {
            Ink(TEXT, GREEN_FILL, 0)
        } else {
            NORMAL
        };
        let mut row = box_row(cols, fill);
        let ink = if selected {
            GOOD
        } else if coverage.is_some() && text.contains(" @ ") {
            Ink(BLUE, PANEL, 0)
        } else {
            fill
        };
        if selected {
            row.text(1, "▌", GOOD);
        }
        row.put(2, &text, ink, cols - 1);
        rows.push(row);
    }
    rows.push(rule(cols, '└', '┘', ""));
    rows
}

fn card_rows(label: &str, lines: &[super::super::views::PanelLine], cols: usize) -> Vec<Row> {
    let mut rows = vec![rule(cols, '┌', '┐', label)];
    for line in lines {
        let mut row = box_row(cols, NORMAL);
        let mut start = 2;
        if let Some(badge) = line.badge {
            let ink = match badge {
                "Workbench" | "Typed receipt" | "Recommended" => GOOD,
                "Agent statement" | "Alternative" => TAB,
                "Decision pending"
                | "Awaiting owner"
                | "May be out of date"
                | "May be out of date · Could not verify" => WARN,
                _ => Ink(BLUE, BLUE_FILL, 1),
            };
            start = row.badge(start, badge, ink);
        }
        if line.could_not_verify {
            start = row.badge(start, "Could not verify", WARN);
        }
        // The label and summary share a row. A long locator continues at full width.
        for (n, paragraph) in line.text.split('\n').enumerate() {
            if n > 0 {
                rows.push(row);
                row = box_row(cols, NORMAL);
                start = 2;
            }
            let text = safe(paragraph, false);
            let mut rest: &str = &text;
            if start > 2
                && let Some(word) = rest.split_whitespace().next()
                && word.chars().map(width).sum::<usize>() > cols.saturating_sub(start + 2)
            {
                rows.push(row);
                row = box_row(cols, NORMAL);
                start = 2;
            }
            loop {
                let room = cols.saturating_sub(start + 2);
                let prefix = fit(rest, room);
                let end = if prefix.len() < rest.len() {
                    prefix.rfind(' ').filter(|&i| i > 0).unwrap_or(prefix.len())
                } else {
                    prefix.len()
                };
                row.put(start, &rest[..end], NORMAL, cols - 2);
                rest = rest[end..].trim_start();
                if rest.is_empty() {
                    break;
                }
                rows.push(row);
                row = box_row(cols, NORMAL);
                start = 2;
            }
        }
        rows.push(row);
    }
    rows.push(rule(cols, '└', '┘', ""));
    rows
}

fn qualified_case_rows(
    title: &str,
    metadata: &str,
    literals: &[String; 2],
    cols: usize,
) -> Vec<Row> {
    let mut rows = vec![rule(cols, '┌', '┐', title)];
    let mut states = box_row(cols, NORMAL);
    let x = states.badge(2, "Qualified", GOOD);
    if x + "Both observations recorded".len() + 4 >= cols {
        rows.push(states);
        states = box_row(cols, NORMAL);
        states.badge(2, "Both observations recorded", GOOD);
    } else {
        states.badge(x, "Both observations recorded", GOOD);
    }
    rows.push(states);
    for line in wrapped(metadata, cols - 4) {
        let mut row = box_row(cols, NORMAL);
        row.put(2, &line, NORMAL, cols - 2);
        rows.push(row);
    }
    for (i, (expect, result)) in [("Expected present", "Found"), ("Expected absent", "Absent")]
        .into_iter()
        .enumerate()
    {
        for part in wrapped(&literals[i], cols - 4) {
            let mut row = box_row(cols, NORMAL);
            row.put(2, &part, NORMAL, cols - 2);
            rows.push(row);
        }
        let mut row = box_row(cols, NORMAL);
        let x = row.put(2, expect, DIM, cols - 2);
        row.badge(x + 2, result, GOOD);
        rows.push(row);
    }
    let mut action = box_row(cols, TAB);
    action.text(1, "▌", GOOD);
    action.text(3, "A  Accept this case", TAB);
    rows.push(action);
    rows.push(rule(cols, '└', '┘', ""));
    rows
}

fn search_rows(page: &SearchPage, selected: usize, cols: usize, wide: bool) -> Vec<Row> {
    let mut rows = vec![rule(cols, '┌', '┐', "Indexed passages")];
    let limit = 2.min(page.passages.len());
    let start = selected.min(page.passages.len().saturating_sub(limit));
    for (i, p) in page.passages.iter().enumerate().skip(start).take(limit) {
        if i != start {
            rows.push(rule(cols, '├', '┤', ""));
        }
        let selected = i == selected;
        let bg = if selected { GREEN_FILL } else { PANEL };
        let mut line = box_row(cols, Ink(TEXT, bg, 0));
        if selected {
            line.text(1, "▌", GOOD);
        }
        let mark = if selected { ">" } else { " " };
        let x = line.put(
            2,
            &format!("{mark} {}  {}  ", i + 1, p.index_name),
            Ink(BLUE, bg, 1),
            cols - 2,
        );
        let path = &p.origin.source_relative_path;
        let cite = &p.hit.citation;
        let locator = format!("{path}:{}–{}", cite.start_line, cite.end_line);
        line.put(x, &locator, Ink(BLUE, bg, 4), cols - 2);
        rows.push(line);
        let extension = std::path::Path::new(path)
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("file");
        let kind = match extension {
            "rs" | "ts" | "tsx" | "js" | "py" | "cs" => "Code",
            "docx" | "pdf" | "md" => "Document",
            "xlsx" | "csv" => "Worksheet",
            other => other,
        };
        let mut meta = box_row(cols, Ink(TEXT, bg, 0));
        if selected {
            meta.text(1, "▌", GOOD);
        }
        let x = meta.put(
            4,
            &format!(
                "Indexed revision {:.8} · {kind}",
                p.origin.publication.revision.to_string()
            ),
            Ink(MUTED, bg, 0),
            cols - 1,
        );
        if p.hit.truncated {
            meta.badge(x + 1, "TRUNCATED", WARN);
        }
        rows.push(meta);
        let first = p
            .hit
            .text
            .lines()
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let excerpt = wrapped(first, cols - 7);
        let take = if selected && wide { 2 } else { 1 };
        for (n, value) in excerpt.iter().take(take).enumerate() {
            let mut line = box_row(cols, Ink(TEXT, bg, 0));
            if selected {
                line.text(1, "▌", GOOD);
            }
            let shortened =
                n + 1 == take && (excerpt.len() > take || p.hit.text.trim().lines().count() > 1);
            let display = if shortened {
                format!("{}…", fit(value, cols - 8).trim_end())
            } else {
                value.clone()
            };
            line.put(4, &display, Ink(TEXT, bg, 0), cols - 1);
            rows.push(line);
        }
    }
    rows.push(rule(cols, '├', '┤', ""));
    let mut count = box_row(cols, NORMAL);
    let more = if page.passages.len() > limit || page.cursor.is_some() {
        " · More results available"
    } else {
        ""
    };
    count.put(
        2,
        &format!("Showing {limit} of {} results{more}", page.passages.len()),
        DIM,
        cols - 1,
    );
    rows.push(count);
    rows.push(rule(cols, '└', '┘', ""));
    rows
}

fn shell(screen: &Screen<'_>, grid: &mut [Row], cols: usize) {
    let title = screen.title;
    let active = match title {
        "Search" | "Evidence" | "Index management" => "Search",
        "Sub-agents" => "Sub-agents",
        "Review decision" | "Turn activity" | "Accept this case" | "QA case review" | "Records"
        | "Trail" => "Records",
        "Commands" | "Help" => "Help",
        _ => "Chat",
    };
    grid[0] = Row::new(cols, Ink(TEXT, HEADER, 0));
    grid[1] = Row::new(cols, Ink(MUTED, HEADER, 0));
    let head = grid[0].text(2, "AIRK WORKBENCH", Ink(TEXT, HEADER, 1));
    if let Some(s) = &screen.status {
        let state = if s.active {
            "Active turn"
        } else {
            "No active turn"
        };
        let right = cols.saturating_sub(state.len() + 2);
        grid[0].put(
            head + 3,
            s.project,
            Ink(TEXT, HEADER, 0),
            right.saturating_sub(1),
        );
        grid[0].text(right, state, Ink(MUTED, HEADER, 0));
    }
    let mut x = 2;
    for tab in ["Search", "Chat", "Sub-agents", "Records", "Help"] {
        x = grid[1].badge(
            x,
            tab,
            if tab == active {
                TAB
            } else {
                Ink(MUTED, HEADER, 0)
            },
        );
    }
    grid[2].text(0, &"─".repeat(cols), Ink(RULE, CANVAS, 0));
    grid[4].text(2, "▌", Ink(GREEN, CANVAS, 1));
    let heading = match title {
        "Search" => "Find evidence",
        "Projects and scope" => "Project and scope",
        other => other,
    };
    grid[4].text(4, heading, Ink(TEXT, CANVAS, 1));
}

fn fixed_rows(screen: &Screen<'_>, cols: usize) -> Vec<Row> {
    let blank = || Row::new(cols, Ink(MUTED, CANVAS, 0));
    let mut rows = Vec::new();
    if let Some(s) = &screen.status {
        let mut row = blank();
        let mut x = row.put(2, s.client, Ink(MUTED, CANVAS, 0), cols.min(25)) + 2;
        let pending = format!("Requests {}", s.requests);
        let recording = s.recording_label();
        let mut chips = vec![
            (
                s.permission,
                if s.permission == "Full access" || s.permission.contains("unavailable") {
                    WARN
                } else {
                    GOOD
                },
            ),
            (
                recording,
                if s.active && !s.recorded {
                    WARN
                } else {
                    Ink(BLUE, BLUE_FILL, 0)
                },
            ),
            (
                pending.as_str(),
                if s.requests > 0 {
                    WARN
                } else {
                    Ink(MUTED, HEADER, 0)
                },
            ),
        ];
        if s.confirming {
            chips.push(("Confirm Send", WARN));
        }
        for (label, ink) in chips {
            if x + label.len() + 3 > cols {
                rows.push(row);
                row = blank();
                x = 2;
            }
            x = row.badge(x, label, ink);
        }
        rows.push(row);
    }
    let mut details: Vec<String> = screen.disclosures.lines().map(str::to_owned).collect();
    if let Some((page, selected)) = screen.results {
        let n = page.passages.len();
        let count = 2.min(n);
        let first = selected.min(n.saturating_sub(count));
        let mut text = format!(
            "Coverage: {} · Showing {}–{} of {}",
            if page.partial { "partial" } else { "complete" },
            usize::from(n > 0) + first,
            first + count,
            n
        );
        if page.truncated {
            text.push_str(" · Results truncated");
        }
        if page.cursor.is_some() {
            text.push_str(" · More available");
        }
        if let Some(p) = page.passages.get(selected) {
            let _ = write!(
                text,
                " · Selected revision {:.8}",
                p.origin.publication.revision.to_string()
            );
            if p.hit.truncated {
                text.push_str(" · Excerpt truncated");
            }
        }
        if let Some(coverage) = details.iter_mut().find(|s| s.starts_with("Coverage: ")) {
            *coverage = text;
        } else {
            details.push(text);
        }
    }
    if screen.status.is_none() && details.is_empty() {
        details.push(screen.scope.to_owned());
    }
    for text in details {
        for part in wrapped(&text, cols - 4) {
            let mut row = blank();
            row.text(2, &part, Ink(MUTED, CANVAS, 0));
            rows.push(row);
        }
    }
    rows
}

fn composer(grid: &mut [Row], screen: &Screen<'_>, input: &str, cols: usize) {
    let end = grid.len();
    grid[end - 4].text(0, &"─".repeat(cols), Ink(RULE, CANVAS, 0));
    let entry = &mut grid[end - 3];
    *entry = Row::new(cols, NORMAL);
    entry.text(2, "▌ >", Ink(GREEN, PANEL, 1));
    if input.is_empty() {
        let placeholder = if screen.title == "Commands" {
            "Filter commands"
        } else if screen.title == "Accept this case" {
            "Type the decision note"
        } else {
            "Type a prompt or / for commands"
        };
        entry.text(6, placeholder, DIM);
    } else {
        let tail = input.rsplit('\n').next().unwrap_or_default();
        let rev: String = safe(tail, false).chars().rev().collect();
        let visible: String = fit(&rev, cols.saturating_sub(7)).chars().rev().collect();
        entry.text(6, &visible, NORMAL);
    }
    let bar = &mut grid[end - 1];
    *bar = Row::new(cols, Ink(TEXT, FOOTER, 0));
    let mut x = 2;
    for part in screen
        .footer
        .split("  ")
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        let (key, label) = part.split_once(' ').unwrap_or((part, ""));
        let key = if key == "Up/Down" { "↑↓" } else { key };
        let label = match label {
            "Place in composer" => "Stage",
            "Stage pin/restore action" => "Stage action",
            other => other,
        };
        if x + key.len() + label.len() + 3 > cols {
            break;
        }
        x = bar.badge(x, key, TAB);
        x = bar.text(x, label, Ink(TEXT, FOOTER, 0)) + 2;
    }
}

pub(super) fn frame(
    screen: &Screen<'_>,
    input: &str,
    offset: usize,
    columns: usize,
    height: usize,
    theme: Theme,
) -> (String, usize, usize) {
    let cols = columns - 1;
    let mut pinned = fixed_rows(screen, cols);
    // Five shell rows, then disclosures, a page indicator, one body row and four input rows.
    let required = 11 + pinned.len();
    if height < required {
        if let Some(notice) = screen.revision_notice {
            for line in wrapped(notice, cols - 2) {
                let mut row = Row::new(cols, DIM);
                row.text(2, &line, DIM);
                pinned.push(row);
            }
        }
        return compact(screen, pinned, cols, height, required, offset, theme);
    }
    let mut grid: Vec<Row> = (0..height)
        .map(|_| Row::new(cols, Ink(TEXT, CANVAS, 0)))
        .collect();
    shell(screen, &mut grid, cols);
    if let Some((results, _)) = screen.results {
        grid[4].text(
            20,
            &format!("Query: {}", results.query),
            Ink(MUTED, CANVAS, 0),
        );
    }
    let width = cols - 4;
    let wide = columns >= 120 && screen.side.is_some();
    let left_width = if wide {
        width * if screen.side_lines.is_empty() { 63 } else { 54 } / 100
    } else {
        width
    };
    let right_x = left_width + 4;
    let main = match screen.results {
        Some((page, idx)) => search_rows(page, idx, left_width, wide),
        None if let Some((metadata, literals)) = screen.qualified_case => {
            qualified_case_rows(screen.main.label, metadata, literals, left_width)
        }
        None if !screen.main_lines.is_empty() => {
            card_rows(screen.main.label, screen.main_lines, left_width)
        }
        None => region(&screen.main, left_width, None),
    };
    let coverage = screen
        .results
        .map(|(p, _)| (p.partial, p.truncated))
        .or_else(|| {
            screen
                .published
                .map(|(ready, total)| (ready < total, false))
        });
    let side = screen
        .side
        .as_ref()
        .map(|r| {
            let room = if wide { cols - right_x - 2 } else { width };
            if screen.side_lines.is_empty() {
                region(r, room, coverage)
            } else {
                card_rows(r.label, screen.side_lines, room)
            }
        })
        .unwrap_or_default();
    let (mut left, right) = if wide {
        (main, side)
    } else {
        let (mut stacked, second) = if screen.primary_first() {
            (main, side)
        } else {
            (side, main)
        };
        stacked.extend(second);
        (stacked, Vec::new())
    };
    if let Some(inspect) = &screen.detail
        && !(wide && screen.results.is_some())
    {
        left.extend(region(inspect, left_width, None));
    }
    let first_body = 6 + pinned.len();
    let page = height - first_body - 4;
    for (idx, row) in pinned.into_iter().enumerate() {
        grid[5 + idx] = row;
    }
    let total = left.len().max(right.len());
    let start = offset.min(total.saturating_sub(page));
    if total > page
        && let Some(indicator) = grid.get_mut(first_body - 1)
    {
        indicator.text(
            2,
            &format!(
                "Rows {}–{} of {total} · PgUp/PgDn",
                start + 1,
                (start + page).min(total)
            ),
            Ink(MUTED, CANVAS, 0),
        );
    }
    for (ordinal, line) in grid.iter_mut().skip(first_body).take(page).enumerate() {
        if let Some(r) = left.get(start + ordinal) {
            line.place(2, r);
        }
        if let Some(r) = right.get(start + ordinal) {
            line.place(right_x, r);
        }
    }
    composer(&mut grid, screen, input, cols);
    (emit(&grid, theme), page, start)
}

fn compact(
    screen: &Screen<'_>,
    pinned: Vec<Row>,
    cols: usize,
    height: usize,
    required: usize,
    offset: usize,
    theme: Theme,
) -> (String, usize, usize) {
    let mut notice = Row::new(cols, Ink(AMBER, CANVAS, 0));
    let warning = format!("Terminal too small: {required} rows needed");
    notice.text(0, &warning, Ink(AMBER, CANVAS, 1));
    let mut disclosures = pinned;
    if disclosures.len() == height {
        return (emit(&disclosures, theme), height, 0);
    }
    if disclosures.len() < height {
        let mut visible = vec![notice];
        if height > disclosures.len() + 1
            && let Some(status) = &screen.status
        {
            let turn = if status.active {
                "Active turn"
            } else {
                "No active turn"
            };
            let mut header = Row::new(cols, Ink(TEXT, CANVAS, 0));
            header.text(
                0,
                &format!("{} · {turn} · {}", screen.title, status.project),
                Ink(TEXT, CANVAS, 0),
            );
            visible.push(header);
        }
        visible.extend(disclosures);
        return (emit(&visible, theme), height, 0);
    }

    // If even disclosures alone exceed the physical viewport, page only those rows.
    if height == 1 {
        disclosures.insert(0, notice);
        let start = offset.min(disclosures.len() - 1);
        return (emit(&disclosures[start..=start], theme), 1, start);
    }
    let page = height - 1;
    let start = offset.min(disclosures.len() - page);
    let end = start + page;
    let hint = format!(
        " · Rows {}–{end}/{} · PgUp/PgDn",
        start + 1,
        disclosures.len()
    );
    notice.text(warning.len(), &hint, Ink(MUTED, CANVAS, 0));
    let mut visible = vec![notice];
    visible.extend(disclosures.drain(start..end));
    (emit(&visible, theme), page, start)
}

fn emit(grid: &[Row], theme: Theme) -> String {
    let mut out = String::new();
    Ink(TEXT, CANVAS, 0).emit(&mut out, theme);
    out.push_str("\x1b[H\x1b[2J");
    let mut last = None;
    for (n, line) in grid.iter().enumerate() {
        let _ = write!(out, "\x1b[{};1H", n + 1);
        line.emit(&mut out, &mut last, theme);
    }
    out.push_str("\x1b[0m");
    out
}
