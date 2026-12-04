// SPDX-License-Identifier: Apache-2.0
//! Shared terminal events and paged rendering.
use super::{ErrorLine, TICK, output_error, owner_error, safe};
mod layout;
pub(super) use layout::{Region, Screen};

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
    Enter,
    Preview,
    Command,
    Send,
    Stop,
    Commands,
    Full,
    Up,
    Down,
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
    if character.is_ascii() || matches!(character, '·' | '–' | '—' | '…' | '↑' | '↓' | '│' | '─')
    {
        1
    } else {
        2
    }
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
    screen: &Screen<'_>,
    input: &str,
    offset: usize,
    columns: usize,
    rows: usize,
) -> (String, usize, usize) {
    layout::frame(
        screen,
        input,
        offset,
        columns,
        rows,
        std::env::var_os("AIRK_WORKBENCH_PLAIN").is_some(),
        std::env::var_os("NO_COLOR").is_none(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_frame_paginates_and_escapes_vendor_controls() {
        let mut screen = Screen::new(
            "Search",
            "Scope",
            "Indexed passages",
            "one\n\u{1b}[31m two\nthree\nfour",
        );
        screen.side = Some(Region {
            label: "Search scope",
            text: "Partial coverage",
        });
        for cols in [80, 119, 120, 180] {
            let (frame, _, _) = layout::frame(&screen, "draft", 0, cols, 36, false, false);
            assert_eq!(frame.contains("G┌─ Search scope"), cols >= 120);
            assert!(frame.contains("Partial coverage") && frame.contains("three"));
            assert!(!frame.contains("\u{1b}[31m"));
        }
        let (frame, page, offset) = layout::frame(&screen, "", 99, 80, 9, true, false);
        assert_eq!(page, 1);
        assert!(offset > 0 && frame.contains(" of ") && frame.contains("four"));
        assert!(!frame.contains('│'));
    }
}
