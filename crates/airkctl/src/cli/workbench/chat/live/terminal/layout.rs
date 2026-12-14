// SPDX-License-Identifier: Apache-2.0
//! Render a terminal viewport from labelled regions. Page offsets count visible rows.
use super::{Theme, fit, width};
use crate::cli::workbench::record_text::safe;
use std::fmt::Write;

pub(in super::super) struct Region<'a> {
    pub label: &'a str,
    pub text: &'a str,
}

pub(in super::super) struct Status<'a> {
    pub project: &'a str,
    pub client: &'a str,
    pub permission: &'a str,
    pub active: bool,
    pub recorded: bool,
    pub requests: usize,
    pub confirming: bool,
}

impl Status<'_> {
    pub(super) fn recording_label(&self) -> &'static str {
        match (self.active, self.recorded) {
            (false, _) => "Recording idle",
            (true, true) => "Recording active",
            (true, false) => "Recording unavailable",
        }
    }

    fn plain_summary(&self) -> String {
        format!(
            "Permission: {} · {} · Pending requests: {}{}",
            self.permission,
            self.recording_label(),
            self.requests,
            if self.confirming {
                " · Confirm Send"
            } else {
                ""
            }
        )
    }
}

pub(in super::super) struct Screen<'a> {
    pub status: Option<Status<'a>>,
    pub qualified_case: Option<(&'a str, &'a [String; 2])>,
    pub main_lines: &'a [super::super::views::PanelLine],
    pub side_lines: &'a [super::super::views::PanelLine],
    pub revision_notice: Option<&'static str>,
    pub published: Option<(usize, usize)>,
    pub results: Option<(&'a super::super::search::SearchPage, usize)>,
    pub title: &'a str,
    pub scope: &'a str,
    pub disclosures: String,
    pub main: Region<'a>,
    pub side: Option<Region<'a>>,
    pub detail: Option<Region<'a>>,
    pub footer: &'a str,
}

impl<'a> Screen<'a> {
    pub(super) fn primary_first(&self) -> bool {
        matches!(self.title, "Review decision" | "Permissions")
    }

    pub fn new(title: &'a str, scope: &'a str, label: &'a str, text: &'a str) -> Self {
        Self {
            status: None,
            qualified_case: None,
            published: None,
            main_lines: &[],
            side_lines: &[],
            revision_notice: None,
            results: None,
            title,
            scope,
            disclosures: String::new(),
            main: Region { label, text },
            side: None,
            detail: None,
            footer: super::COMMAND_FOOTER,
        }
    }
}

pub(super) fn wrapped(text: &str, room: usize) -> Vec<String> {
    let text = safe(text, true).replace('\t', "    ");
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for part in line.split_inclusive(' ') {
            let word = part.trim_end_matches(' ');
            let word_width: usize = word.chars().map(width).sum();
            if used != 0 && word_width <= room && used + word_width > room {
                lines.push(std::mem::take(&mut row));
                used = 0;
            }
            for ch in part.chars() {
                let cells = width(ch);
                if used + cells > room && !row.is_empty() {
                    if ch == ' ' {
                        continue;
                    }
                    lines.push(std::mem::take(&mut row));
                    used = 0;
                }
                if cells <= room {
                    row.push(ch);
                    used += cells;
                }
            }
        }
        lines.push(row);
    }
    lines
}

fn panel(region: &Region<'_>, room: usize, plain: bool) -> Vec<String> {
    if plain {
        let mut rows = vec![fit(region.label, room)];
        rows.extend(wrapped(region.text, room));
        return rows;
    }
    let heading = format!("┌─ {} ", fit(region.label, room.saturating_sub(5)));
    let mut rows = vec![format!(
        "{heading}{}┐",
        "─".repeat(room.saturating_sub(heading.chars().count() + 1))
    )];
    rows.extend(
        wrapped(region.text, room.saturating_sub(4).max(1))
            .into_iter()
            .map(|line| {
                format!(
                    "│ {line}{}│",
                    " ".repeat(room.saturating_sub(line.chars().map(width).sum::<usize>() + 3))
                )
            }),
    );
    rows.push(format!("└{}┘", "─".repeat(room.saturating_sub(2))));
    rows
}

fn paint_row(buf: &mut String, line: &str, color: bool) {
    let style = if !color {
        ""
    } else if line.starts_with("│ >") {
        "\x1b[1;7m"
    } else if line.starts_with(['┌', '└']) {
        "\x1b[1m"
    } else {
        ""
    };
    buf.push_str(style);
    buf.push_str(line);
    if !style.is_empty() {
        buf.push_str("\x1b[0m");
    }
}

pub(super) fn view_label(screen: &Screen<'_>) -> String {
    if screen.scope.is_empty() {
        screen.title.into()
    } else {
        format!("{} / {}", screen.scope, screen.title)
    }
}

pub(super) fn composer_rows(input: &str, room: usize) -> Vec<String> {
    let mut rows: Vec<_> = input
        .rsplit('\n')
        .take(3)
        .map(|line| {
            let reverse: String = safe(line, false).chars().rev().collect();
            fit(&reverse, room).chars().rev().collect()
        })
        .collect();
    rows.reverse();
    let lines = input.bytes().filter(|byte| *byte == b'\n').count() + 1;
    if lines > 1 {
        rows.push(fit(&format!("({lines} lines, F5 to review)"), room));
    }
    rows
}

pub(super) fn footer_rows(footer: &str, room: usize) -> Vec<String> {
    if room < 100
        && let Some((before, after)) = footer.split_once(" · Ctrl+C")
    {
        let mut rows = wrapped(before, room);
        rows.extend(wrapped(&format!("Ctrl+C{after}"), room));
        return rows;
    }
    wrapped(footer, room)
}

pub(super) fn frame(
    screen: &Screen<'_>,
    input: &str,
    offset: usize,
    columns: usize,
    rows: usize,
    plain: bool,
    theme: Option<Theme>,
) -> (String, usize, usize) {
    let color = theme.is_some();
    if let Some(theme) = theme
        && !plain
        && rows > 0
        && columns >= 40
    {
        return super::rich::frame(screen, input, offset, columns, rows, theme);
    }
    let room = columns.saturating_sub(1).max(1);
    let mut buf = String::from("\x1b[H\x1b[2J");
    let accent = if color && !plain { "\x1b[1m" } else { "" };
    let reset = if accent.is_empty() { "" } else { "\x1b[0m" };
    let _ = write!(buf, "{accent}{}{reset}", fit(&view_label(screen), room));
    if rows < 9 || room < 20 {
        let _ = write!(buf, "\r\n{}", fit("Enlarge terminal. F10 exits.", room));
        return (buf, 1, 0);
    }
    let mut pinned = screen
        .status
        .as_ref()
        .map(|s| wrapped(&s.plain_summary(), room))
        .unwrap_or_default();
    if !screen.disclosures.is_empty() {
        pinned.extend(wrapped(&screen.disclosures, room));
    }
    let entry = composer_rows(input, room.saturating_sub(2));
    let footer = footer_rows(screen.footer, room);
    let extra = entry.len().saturating_sub(1) + footer.len().saturating_sub(1);
    let chrome = 8 - usize::from(footer.len() > 1);
    if rows <= chrome + pinned.len() + extra {
        buf.push_str("\r\nEnlarge terminal to see all disclosures.");
        if let Some(notice) = screen.revision_notice {
            pinned.extend(wrapped(notice, room));
        }
        for line in pinned {
            let _ = write!(buf, "\r\n{line}");
        }
        return (buf, 1, 0);
    }
    let page = rows - chrome - pinned.len() - extra;
    let (mut left, right, split) = if let Some(side) = &screen.side {
        if columns >= 120 && !plain {
            let split = room * 63 / 100;
            (
                panel(&screen.main, split - 2, false),
                panel(side, room - split, false),
                split,
            )
        } else {
            let (first, second) = if screen.primary_first() {
                (&screen.main, side)
            } else {
                (side, &screen.main)
            };
            let mut stack = panel(first, room, plain);
            stack.extend(panel(second, room, plain));
            (stack, Vec::new(), 0)
        }
    } else {
        (panel(&screen.main, room, plain), Vec::new(), 0)
    };
    if let Some(detail) = &screen.detail {
        left.extend(panel(
            detail,
            if split == 0 { room } else { split - 2 },
            plain,
        ));
    }
    let total = left.len().max(right.len());
    let start = offset.min(total.saturating_sub(page));
    let end = (start + page).min(total);
    buf.push_str("\r\n\r\n");
    for line in pinned {
        let _ = write!(buf, "{line}\r\n");
    }
    if total > page {
        let _ = write!(buf, "Rows {}–{} of {} · PgUp/PgDn", start + 1, end, total);
    }
    for n in start..end {
        buf.push_str("\r\n");
        if let Some(line) = left.get(n) {
            paint_row(&mut buf, line, color && !plain);
        }
        if let Some(line) = right.get(n) {
            let _ = write!(buf, "\x1b[{}G", split + 1);
            paint_row(&mut buf, line, color && !plain);
        }
    }
    for _ in end - start..page {
        buf.push_str("\r\n");
    }
    buf.push_str("\r\n");
    for (index, line) in entry.iter().enumerate() {
        if index == 0 {
            let _ = write!(buf, "\r\n{accent}> {reset}{line}");
        } else {
            let _ = write!(buf, "\r\n  {line}");
        }
    }
    for line in footer {
        let _ = write!(buf, "\r\n{line}");
    }
    (buf, page, start)
}
