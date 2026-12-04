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
    fn preview_displays_both_snapshot_warning_chips_with_their_own_locators() {
        use super::super::views::PanelLine;
        let lines = [
            PanelLine::tagged("May be out of date", "changed.md"),
            PanelLine::tagged("May be out of date · Could not verify", "unverified.md"),
            PanelLine::text("current.md"),
        ];
        let mut screen = Screen::new("Outgoing preview", "Project", "Draft", "Reviewed input");
        screen.side = Some(Region { label: "Attachment and context", text: "" });
        screen.side_lines = &lines;
        for cols in [80, 120] {
            let (frame, _, _) = layout::frame(&screen, "", 0, cols, 48, false, true);
            let mut previous = 0;
            for expected in ["May be out of date", "changed.md", "May be out of date · Could not verify", "unverified.md", "current.md"] {
                let offset = frame[previous..].find(expected).unwrap_or_else(|| panic!("{cols} columns: {expected}"));
                previous += offset + expected.len();
            }
            assert_eq!(frame.matches("May be out of date").count(), 2);
        }
    }

    #[test]
    fn terminal_short_color_frames_reserve_every_disclosure_before_the_composer() {
        let search = super::super::search::SearchPage {
            partial: true,
            truncated: true,
            cursor: Some("next".into()),
            ..Default::default()
        };
        let body = "deliberately long panel\n".repeat(40);
        let destination = "Destination: Claude Code configured account · 3050 / 4096 attachment bytes · 0 omitted";
        for (title, detail, expected) in [
            (
                "Projects and scope",
                "Index coverage: 2 of 3 published",
                "2 of 3 published",
            ),
            ("Search", "Coverage: partial", "More available"),
            (
                "Draft evidence",
                "Selected evidence 1 of 3 · Indexed revision 12345678",
                "12345678",
            ),
            ("Outgoing preview", "", "3050 / 4096"),
            ("Permissions", "", "Requests 2"),
            ("Sub-agents", "", "Requests 2"),
            ("Records", "", "Requests 2"),
            ("Trail", "", "Requests 2"),
            ("Activity", "", "Requests 2"),
            ("Commands", "", "Requests 2"),
            ("Help", "", "Requests 2"),
            ("Local scoring", "", "Requests 2"),
            (
                "Local scoring",
                "Model download · 1234 bytes · GPU",
                "1234 bytes",
            ),
            (
                "Permissions",
                "Write guide.md · Outside the intended write folder",
                "guide.md",
            ),
            (
                "Permissions",
                "Intended write folder: Manuscript\nThis client can write elsewhere.",
                "This client can write elsewhere.",
            ),
            (
                "Turn activity",
                "Revision unavailable · More recorded activity",
                "More recorded activity",
            ),
            (
                "Review decision",
                "Save hold decision · 2 citations",
                "2 citations",
            ),
        ] {
            let mut screen = Screen::new(title, "scope", "Panel", &body);
            screen.status = Some(Status {
                project: "Manuscript exports",
                client: "claude",
                permission: "Ask before editing",
                active: false,
                recorded: false,
                requests: 2,
                confirming: true,
            });
            screen.results = (title == "Search").then_some((&search, 0));
            screen.disclosures = [detail, destination]
                .into_iter()
                .filter(|row| !row.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            for cols in [80, 120] {
                for height in 9..=18 {
                    for offset in [0, 99] {
                        let (out, _, _) = layout::frame(
                            &screen,
                            "composer marker",
                            offset,
                            cols,
                            height,
                            false,
                            true,
                        );
                        for witness in [
                            expected,
                            "Ask before editing",
                            "Recording idle",
                            "Requests 2",
                            "Confirm Send",
                            "Claude Code configured account",
                            "3050 / 4096",
                            "0 omitted",
                        ] {
                            assert!(out.contains(witness), "{cols}x{height} {title}: {witness}");
                        }
                        if title == "Search" {
                            assert!(
                                out.contains("Results truncated")
                                    && out.contains("Coverage: partial")
                            );
                        }
                        assert_ne!(
                            out.contains("Terminal too small:"),
                            out.contains("composer marker")
                        );
                        if title == "Draft evidence" {
                            let required = if cols == 80 { 15 } else { 14 };
                            assert_eq!(out.contains("Terminal too small:"), height < required);
                        }
                        if height == 18 {
                            assert!(out.contains("composer marker"));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn terminal_management_compact_and_paged_views_keep_the_declared_target() {
        let screen = super::super::index_setup::management_screen(
            Status {
                project: "Payout CSV",
                client: "Claude Code",
                permission: "Ask before editing",
                active: false,
                recorded: false,
                requests: 0,
                confirming: false,
            },
            "Payments spec",
            "settlement date",
            "ordinary management body",
        );
        for width in [80, 120] {
            for height in [12, 2] {
                let mut offset = 0;
                let mut observed = String::new();
                loop {
                    let (frame, page, start) = layout::frame(
                        &screen,
                        "composer marker",
                        offset,
                        width,
                        height,
                        false,
                        true,
                    );
                    assert!(
                        !frame.contains("composer marker")
                            && !frame.contains("ordinary management body")
                    );
                    observed.push_str(&frame);
                    if height == 12 || start < offset {
                        break;
                    }
                    offset += page;
                }
                for disclosure in [
                    "Management target: Payments spec",
                    "Retained query: settlement date",
                    "Ask before editing",
                    "Recording idle",
                    "Requests 0",
                ] {
                    assert!(
                        observed.contains(disclosure),
                        "{width}x{height}: {disclosure}"
                    );
                }
            }
        }
    }

    #[test]
    fn terminal_can_page_all_disclosures_when_the_viewport_cannot_hold_their_text() {
        let mut screen = Screen::new("Draft evidence", "scope", "Panel", "ordinary panel");
        screen.disclosures = (0..9)
            .map(|n| format!("disclosure-{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        for cols in [80, 120] {
            for height in [1, 3] {
                let mut offset = 0;
                let mut pages = String::new();
                loop {
                    let (out, page, start) = layout::frame(
                        &screen,
                        "composer marker",
                        offset,
                        cols,
                        height,
                        false,
                        true,
                    );
                    assert!(!out.contains("composer marker") && !out.contains("ordinary panel"));
                    pages.push_str(&out);
                    if start < offset {
                        break;
                    }
                    offset += page;
                }
                assert!(pages.contains("Terminal too small:"));
                for n in 0..9 {
                    assert!(pages.contains(&format!("disclosure-{n}")));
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
