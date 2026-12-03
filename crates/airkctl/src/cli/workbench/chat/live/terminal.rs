// SPDX-License-Identifier: Apache-2.0
//! Shared terminal events and paged rendering.
use super::{ErrorLine, TICK, output_error, owner_error, safe};
use std::fmt::Write;

#[cfg(any(unix, test))]
mod keys;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::Terminal;
#[cfg(windows)]
pub(super) use windows::Terminal;

const ENTER: &str = "\x1b[?1049h\x1b[?25l";
const LEAVE: &str = "\x1b[0m\x1b[?25h\x1b[?1049l";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Input {
    Character(char),
    Backspace,
    Newline,
    Preview,
    Command,
    Send,
    Stop,
    Commands,
    PageUp,
    PageDown,
    Top,
    Bottom,
    Clear,
    #[cfg(windows)]
    Resize,
    Quit,
}

fn width(character: char) -> usize {
    if character.is_ascii() { 1 } else { 2 }
}

fn fit(text: &str, room: usize) -> String {
    let mut used = 0;
    safe(text, false)
        .chars()
        .take_while(|&character| {
            used += width(character);
            used <= room
        })
        .collect()
}

fn frame(
    title: &str,
    scope: &str,
    body: &str,
    input: &str,
    offset: usize,
    columns: usize,
    rows: usize,
) -> (String, usize, usize) {
    let room = columns.saturating_sub(1).max(1);
    let page = rows.saturating_sub(5).max(1);
    let color = if std::env::var_os("NO_COLOR").is_none() {
        "\x1b[1;36m"
    } else {
        ""
    };
    let mut frame = String::from("\x1b[H\x1b[2J");
    let _ = write!(
        frame,
        "{color}{}\x1b[0m",
        fit(&format!("AIRK WORKBENCH  /  {title}"), room)
    );
    if rows < 6 {
        let _ = write!(frame, "\r\n{}", fit("Enlarge terminal. F10 exits.", room));
        return (frame, page, 0);
    }
    let safe_body = safe(body, true).replace('\t', "    ");
    let mut lines = Vec::new();
    for line in safe_body.split('\n') {
        let mut current = String::new();
        let mut used = 0;
        for ch in line.chars() {
            let cost = width(ch);
            if used + cost > room && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            if cost <= room {
                current.push(ch);
                used += cost;
            }
        }
        lines.push(current);
    }
    let start = offset.min(lines.len().saturating_sub(page));
    let last = (start + page).min(lines.len());
    let label = if lines.len() > page {
        format!("[{}–{} of {}]  {scope}", start + 1, last, lines.len())
    } else {
        scope.to_owned()
    };
    let _ = write!(frame, "\r\n{}", fit(&label, room));
    for line in &lines[start..last] {
        let _ = write!(frame, "\r\n{line}");
    }
    for _ in last - start..page {
        frame.push_str("\r\n");
    }
    let mut tail = String::new();
    let mut used = 2;
    let last_line = input.rsplit('\n').next().unwrap_or_default();
    for ch in safe(last_line, false).chars().rev() {
        used += width(ch);
        if used > room {
            break;
        }
        tail.push(ch);
    }
    let tail: String = tail.chars().rev().collect();
    let _ = write!(frame, "\r\n{color}{}\x1b[0m{tail}", fit("> ", room));
    let _ = write!(
        frame,
        "\r\n{}",
        fit(
            "F1 Actions  F2 Run  F5 Preview  F6 Send  F8 Stop  F10 Exit  PgUp/PgDn",
            room
        )
    );
    (frame, page, start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_frame_paginates_and_escapes_vendor_controls() {
        let (frame, page, _) = frame(
            "Preview",
            "Scope",
            "one\n\u{1b}[31m two\nthree\nfour",
            "draft",
            1,
            60,
            7,
        );
        assert_eq!(page, 2);
        assert!(frame.contains("2–3 of 4"));
        assert!(frame.contains("two") && frame.contains("three"));
        assert!(!frame.contains("\u{1b}[31m"));
        assert!(frame.contains("> "));
    }
}
