// SPDX-License-Identifier: Apache-2.0
//! Shared terminal events and paged rendering.
use super::{ErrorLine, TICK, output_error, owner_error, safe};
mod layout;
mod rich;
pub(super) use layout::{Region, Screen, Status};

#[cfg(any(unix, test))]
mod keys;
#[cfg(unix)]
mod signals;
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
    #[cfg(any(unix, test))]
    Paste {
        text: String,
        limited: bool,
    },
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

pub(super) fn color_mode() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::env::var_os("AIRK_WORKBENCH_PLAIN").is_none()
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
        color_mode(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "driven inside its own terminal by terminal_restore.py"]
    fn terminal_restoration_child() {
        let scenario = std::env::var("AIRK_TEST_TERMINAL_END").unwrap();
        let rendezvous =
            std::path::PathBuf::from(std::env::var_os("AIRK_TEST_TERMINAL_READY").unwrap());
        let outcome = std::panic::catch_unwind(|| -> Result<(), ErrorLine> {
            let mut terminal = Terminal::open()?;
            std::fs::write(&rendezvous, b"entered").unwrap();
            match scenario.as_str() {
                "normal" => Ok(()),
                "error" => Err(output_error()),
                "panic" => panic!("expected fixture unwind"),
                _ => {
                    #[cfg(windows)]
                    if scenario == "close_callback" {
                        super::windows::simulate_close_for_test();
                    }
                    loop {
                        if terminal.read()? == Some(Input::Quit) {
                            break Ok(());
                        }
                    }
                }
            }
        });
        match scenario.as_str() {
            "error" => assert!(matches!(outcome, Ok(Err(_)))),
            "panic" => assert!(outcome.is_err()),
            _ => assert!(matches!(outcome, Ok(Ok(())))),
        }
    }

    #[test]
    fn terminal_keeps_disclosures_while_paging_long_sources() {
        let project = "project".repeat(75);
        let excerpt = "indexed passage\n".repeat(140);
        let mut screen = Screen::new("Search", &project, "Results", &excerpt);
        screen.side = Some(Region {
            label: "Search scope",
            text: &project,
        });
        screen.disclosures="Permission: Ask before editing · Recording active · Pending requests: 3\nCoverage: partial · Showing 6–9 of 29 · Results truncated · Selected revision 12345678\nDestination: selected client · 312 / 4096 attachment bytes · 2 omitted".into();
        for cols in [80, 120] {
            for off in [0, 50] {
                let (shown, _, _) = layout::frame(&screen, "command", off, cols, 36, false, false);
                for wanted in [
                    "Ask before editing",
                    "Recording active",
                    "Pending requests: 3",
                    "Coverage: partial",
                    "Showing 6–9 of 29",
                    "Results truncated",
                    "12345678",
                    "selected client",
                    "312 / 4096",
                    "2 omitted",
                    "> command",
                ] {
                    assert!(shown.contains(wanted), "{cols} columns: {wanted}");
                }
            }
        }
    }

    #[test]
    fn terminal_color_search_retains_permission_recording_and_preview_while_paging() {
        let page = super::super::search::SearchPage {
            partial: true,
            truncated: true,
            ..Default::default()
        };
        let body = "source\n".repeat(80);
        let mut screen = Screen::new("Search", "Example", "Indexed passages", &body);
        screen.status = Some(Status {
            project: "Example",
            client: "codex",
            permission: "Full access",
            active: true,
            recorded: false,
            requests: 2,
            confirming: true,
        });
        screen.results = Some((&page, 0));
        screen.disclosures = "Permission: Full access\nCoverage: partial\nDestination: codex · 312 / 4096 attachment bytes · 2 omitted".into();
        for cols in [80, 120] {
            for offset in [0, usize::MAX] {
                let (frame, _, _) = layout::frame(&screen, "draft", offset, cols, 36, false, true);
                for disclosure in [
                    "Full access",
                    "Recording unavailable",
                    "Requests 2",
                    "Confirm Send",
                    "Coverage: partial",
                    "Results truncated",
                    "Destination: codex",
                    "312 / 4096",
                    "2 omitted",
                ] {
                    assert!(frame.contains(disclosure), "{cols} columns: {disclosure}");
                }
            }
        }
    }

    #[test]
    fn terminal_safely_displays_directional_controls_in_labels_paths_and_output() {
        let data = "map\u{202e}.txt\u{2069}";
        let screen = Screen::new(data, data, data, "agent\u{202d} says\u{2067}שלום");
        let (frame, _, _) = layout::frame(&screen, data, 0, 80, 36, false, false);
        assert!(
            frame.contains(r"map\u{202e}.txt\u{2069}")
                && frame.contains(r"agent\u{202d} says\u{2067}שלום")
        );
        assert!(!frame.contains(['\u{202e}', '\u{2069}', '\u{202d}', '\u{2067}']));
    }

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
            assert!(
                frame.contains("Partial coverage")
                    && frame.contains("two")
                    && frame.contains("three")
            );
            assert!(frame.contains("> draft"));
            assert!(!frame.contains("\u{1b}[31m"));
        }
        let (frame, page, offset) = layout::frame(&screen, "", 99, 80, 9, true, false);
        assert_eq!(page, 1);
        assert_eq!(offset, 6);
        assert!(frame.contains("Rows 7–7 of 7") && frame.contains("four") && frame.contains("> "));
        assert!(!frame.contains('│'));
    }
}
