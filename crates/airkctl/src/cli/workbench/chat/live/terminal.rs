// SPDX-License-Identifier: Apache-2.0
//! Shared terminal events and paged rendering.
use super::{ErrorLine, TICK, output_error, owner_error, safe};
mod layout;
mod rich;
mod theme;
pub(super) use layout::{Region, Screen, Status};
use theme::Theme;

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

pub(super) const COMMAND_FOOTER: &str =
    "Enter: run /command or preview text · F5 preview · Ctrl+C stop/exit · F1 commands";

#[derive(Default)]
pub(super) struct Editor {
    pub composer: String,
    pub filter: Option<String>,
    pub resuming: bool,
    pub pasted: bool,
    pub limited: bool,
    pub returned: Returned,
    pub idle_exit: IdleExit,
}

/// A command that was refused before it ran. It waits alone in the composer.
#[derive(Default)]
pub(super) struct Returned(String);

impl Returned {
    pub(super) fn put_back(&mut self, composer: &mut String, command: String) {
        self.0.clone_from(&command);
        *composer = command;
    }

    /// Keys typed before the refusal appeared belong to the next command. A slash
    /// therefore starts that command instead of joining the one that waits.
    pub(super) fn edit(&mut self, composer: &mut String, key: &Input) -> bool {
        let waiting = std::mem::take(&mut self.0);
        if !waiting.is_empty() && waiting == *composer && *key == Input::Character('/') {
            composer.clear();
        }
        edit_text(composer, key)
    }
}

#[cfg(test)]
#[test]
fn a_refused_command_waits_alone_and_never_joins_the_next_one() {
    let refused = || {
        let mut editor = Editor::default();
        editor
            .returned
            .put_back(&mut editor.composer, "/evidence add 1".into());
        editor
    };
    let type_text = |editor: &mut Editor, text: &str| {
        for ch in text.chars() {
            editor
                .returned
                .edit(&mut editor.composer, &Input::Character(ch));
        }
    };
    let run = |editor: &mut Editor| {
        Event::poll(false, Some(&mut editor.composer), None, || {
            Ok(Some(Input::Enter))
        })
        .unwrap()
    };

    let mut editor = refused();
    assert_eq!(run(&mut editor), Event::Run("/evidence add 1".into()));

    let mut editor = refused();
    type_text(&mut editor, "/draft show");
    assert_eq!(run(&mut editor), Event::Run("/draft show".into()));

    // Correcting the waiting command keeps it, and a later slash is ordinary text.
    let mut editor = refused();
    type_text(&mut editor, "2 a/b");
    assert_eq!(editor.composer, "/evidence add 12 a/b");

    let mut editor = refused();
    for ch in "/draft show".chars() {
        assert!(editor.edit_offline(Input::Character(ch)));
    }
    assert_eq!(editor.composer, "/draft show");
}

pub(super) const EXIT_NOTICE: &str = "Press Ctrl+C again within two seconds to exit.";
pub(super) const STOP_OFFLINE: &str = "A running turn cannot be stopped until AIRK reconnects.";

pub(super) fn before_read<R>(
    screen: &Screen<'_>,
    paint: impl FnOnce(&Screen<'_>) -> Result<(), ErrorLine>,
    read: impl FnOnce() -> R,
) -> Result<R, ErrorLine> {
    paint(screen)?;
    Ok(read())
}

#[cfg(all(test, windows))]
pub(super) fn plain_test_frame(screen: &Screen<'_>, input: &str) -> String {
    layout::frame(screen, input, 0, 80, 24, true, None).0
}

#[derive(Default)]
pub(super) struct IdleExit(Option<std::time::Instant>);

impl IdleExit {
    pub(super) fn press(&mut self, now: std::time::Instant) -> bool {
        if self.armed(now) {
            self.0 = None;
            true
        } else {
            self.0 = Some(now);
            false
        }
    }

    pub(super) fn armed(&self, now: std::time::Instant) -> bool {
        self.0.is_some_and(|previous| {
            now.saturating_duration_since(previous) <= std::time::Duration::from_secs(2)
        })
    }

    pub(super) fn clear(&mut self) {
        self.0 = None;
    }
}

/// A running turn takes Ctrl+C and F8 from every view, also with the Actions list open.
pub(super) fn stop_running(
    key: Input,
    active: bool,
    filter: &mut Option<String>,
    idle_exit: &mut IdleExit,
) -> Input {
    if active && matches!(key, Input::Interrupt | Input::Stop) {
        idle_exit.clear();
        *filter = None;
        Input::Stop
    } else {
        key
    }
}

#[cfg(test)]
#[test]
fn f8_and_ctrl_c_stop_a_running_turn_behind_the_actions_list() {
    for stop in [Input::Stop, Input::Interrupt] {
        let mut filter = Some("/exc".to_owned());
        let mut exit = IdleExit::default();
        assert_eq!(
            stop_running(stop, true, &mut filter, &mut exit),
            Input::Stop
        );
        assert_eq!(filter, None, "the closed list lets the turn receive Stop");
    }
    // With no running turn, each key keeps its own meaning and the list stays.
    for idle in [Input::Stop, Input::Interrupt] {
        let mut filter = Some("/exc".to_owned());
        let same = matches!(idle, Input::Stop);
        let key = stop_running(idle, false, &mut filter, &mut IdleExit::default());
        assert_eq!(matches!(key, Input::Stop), same);
        assert_eq!(filter.as_deref(), Some("/exc"));
    }
}

impl Editor {
    pub fn visible(&self) -> &str {
        self.filter.as_deref().unwrap_or(&self.composer)
    }

    // Disconnected input can edit the focused field or quit. No action is queued.
    pub fn edit_offline(&mut self, key: Input) -> bool {
        if matches!(key, Input::Quit) {
            return false;
        }
        if matches!(key, Input::Interrupt) {
            return !self.idle_exit.press(std::time::Instant::now());
        }
        if let Some(filter) = &mut self.filter {
            edit_filter(filter, &key);
        } else {
            self.pasted |= matches!(key, Input::Paste { .. });
            self.limited |= self.returned.edit(&mut self.composer, &key);
            self.pasted &= !self.composer.is_empty();
        }
        true
    }

    pub fn drain_offline(
        &mut self,
        mut read: impl FnMut() -> Result<Option<Input>, ErrorLine>,
    ) -> Result<bool, ErrorLine> {
        while let Some(key) = read()? {
            if !self.edit_offline(key) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

pub(super) fn take_preview_edit(
    input: &mut String,
    pasted: &mut bool,
    limited: &mut bool,
    draft_prompt: &str,
) -> Option<String> {
    let prompt = (!input.is_empty()).then(|| std::mem::take(input))?;
    *pasted = false;
    *limited = false;
    (prompt != draft_prompt).then_some(prompt)
}

#[cfg(test)]
#[test]
fn previewing_the_same_paste_clears_flags_so_enter_runs_the_next_command() {
    let mut editor = Editor {
        composer: "The same prompt".into(),
        pasted: true,
        limited: true,
        ..Editor::default()
    };
    assert_eq!(
        compose_key(Input::Command, editor.pasted, &editor.composer),
        Input::Preview
    );
    assert_eq!(
        take_preview_edit(
            &mut editor.composer,
            &mut editor.pasted,
            &mut editor.limited,
            "The same prompt"
        ),
        None
    );
    assert!(editor.composer.is_empty());
    editor.composer = "/find relay".into();
    let composer = (!editor.pasted).then_some(&mut editor.composer);
    assert_eq!(
        Event::poll(false, composer, None, || Ok(Some(Input::Enter))).unwrap(),
        Event::Run("/find relay".into())
    );
    assert!(!editor.pasted && !editor.limited);
}

pub(super) fn compose_key(key: Input, pasted: bool, text: &str) -> Input {
    match key {
        Input::Enter => Input::Preview,
        Input::Command if pasted && !super::typed_slash_command(text) => Input::Preview,
        other => other,
    }
}

#[cfg(test)]
#[test]
fn only_physical_f2_runs_a_single_line_slash_command_with_pasted_text() {
    let text = "/trail pasted-id";
    assert_eq!(compose_key(Input::Enter, true, text), Input::Preview);
    assert_eq!(compose_key(Input::Command, true, text), Input::Command);
    assert_eq!(
        compose_key(Input::Command, true, "/search x\n/send"),
        Input::Preview
    );
    for key in [Input::Enter, Input::Command] {
        assert_eq!(compose_key(key, true, "SEND 07070707"), Input::Preview);
    }
    assert_eq!(
        compose_key(Input::Command, false, "SEND 07070707"),
        Input::Command
    );
}

pub(super) fn edit_filter(filter: &mut String, key: &Input) -> bool {
    match key {
        Input::Character(_) | Input::Backspace => {}
        Input::Paste { .. } => {}
        _ => return false,
    }
    edit_text(filter, key);
    true
}

pub(super) fn edit_text(text: &mut String, key: &Input) -> bool {
    let mut character = [0; 4];
    let (added, limited) = match key {
        Input::Character(ch) => (ch.encode_utf8(&mut character) as &str, false),
        Input::Newline => ("\n", false),
        Input::Paste { text, limited } => (text.as_str(), *limited),
        Input::Backspace => {
            text.pop();
            return false;
        }
        _ => return false,
    };
    let room = super::INPUT_LIMIT.saturating_sub(text.len());
    text.push_str(&added[..added.floor_char_boundary(room)]);
    limited || added.len() > room
}

impl Terminal {
    pub(super) fn read_pending(&mut self) -> Result<Option<Input>, ErrorLine> {
        while self.has_pending_input()? {
            if let Some(key) = self.read()? {
                return Ok(Some(key));
            }
        }
        #[cfg(unix)]
        self.finish_recovery_input();
        Ok(None)
    }
}

#[cfg(test)]
#[test]
fn enter_submits_a_typed_command_but_leaves_pasted_or_plain_text_for_preview() {
    let mut typed = "/search orchard".to_owned();
    assert_eq!(
        Event::poll(false, Some(&mut typed), None, || Ok(Some(Input::Enter))).unwrap(),
        Event::Run("/search orchard".into()),
    );
    assert!(typed.is_empty());

    let mut prose = "Search the orchard notes".to_owned();
    assert_eq!(
        Event::poll(false, Some(&mut prose), None, || Ok(Some(Input::Enter))).unwrap(),
        Event::Key(Input::Enter),
    );
    assert_eq!(prose, "Search the orchard notes");
    assert_eq!(
        Event::poll(false, None, None, || Ok(Some(Input::Enter))).unwrap(),
        Event::Key(Input::Enter),
    );
}

#[cfg(test)]
#[test]
fn idle_interrupt_requires_two_presses_within_two_seconds() {
    use std::time::{Duration, Instant};
    let first = Instant::now();
    let mut exit = IdleExit::default();

    assert!(!exit.press(first));
    assert!(exit.armed(first));
    assert!(exit.press(first + Duration::from_secs(2)));
    assert!(!exit.armed(first + Duration::from_secs(2)));

    assert!(!exit.press(first + Duration::from_secs(3)));
    assert!(!exit.press(first + Duration::from_secs(6)));
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Event {
    Refresh,
    Idle,
    Run(String),
    Key(Input),
}

impl Event {
    pub fn poll(
        refresh_due: bool,
        composer: Option<&mut String>,
        confirmation: Option<airk_core::identity::Incarnation>,
        read: impl FnOnce() -> Result<Option<Input>, ErrorLine>,
    ) -> Result<Self, ErrorLine> {
        // Leave the terminal queue untouched while the service observes scope.
        if refresh_due {
            return Ok(Self::Refresh);
        }
        Ok(match (read()?, composer) {
            // Physical F2 submits once, even if its admission check refuses.
            (Some(Input::Command), Some(text)) => Self::Run(std::mem::take(text)),
            (Some(Input::Enter), Some(text))
                if super::typed_slash_command(text)
                    || confirmation
                        .is_some_and(|code| super::matches_confirmation(&code, text)) =>
            {
                Self::Run(std::mem::take(text))
            }
            (Some(key), _) => Self::Key(key),
            (None, _) => Self::Idle,
        })
    }

    pub fn before_scope_check<R>(
        &self,
        pending: Option<&Screen<'_>>,
        paint: impl FnOnce(&Screen<'_>) -> Result<(), ErrorLine>,
        read: impl FnOnce() -> R,
    ) -> Result<R, ErrorLine> {
        // Navigation keeps the current frame while the service checks its scope.
        match (self, pending) {
            (Self::Key(Input::Up | Input::Down | Input::Full), _) | (_, None) => Ok(read()),
            (_, Some(screen)) => before_read(screen, paint, read),
        }
    }

    pub fn checks_scope(&self) -> bool {
        matches!(
            self,
            Self::Refresh
                | Self::Run(_)
                | Self::Key(
                    Input::Up
                        | Input::Down
                        | Input::Full
                        | Input::Command
                        | Input::Preview
                        | Input::Enter
                        | Input::Send
                )
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Input {
    Character(char),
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
    Interrupt,
    Commands,
    Full,
    AddFolder,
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
    theme: Theme,
) -> (String, usize, usize) {
    layout::frame(
        screen,
        input,
        offset,
        columns,
        rows,
        std::env::var_os("AIRK_WORKBENCH_PLAIN").is_some(),
        color_mode().then_some(theme),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_palettes_share_content_and_honor_plain_output() {
        let screen = Screen::new("Outgoing preview", "Scope", "Packet", "Review this packet");
        for cols in [80, 120] {
            let paint = |theme| layout::frame(&screen, "draft", 0, cols, 36, false, theme).0;
            let dark = paint(Some(Theme::Dark));
            let light = paint(Some(Theme::Light));
            assert!(light.contains("48;2;242;244;248m") && light.contains("48;2;255;255;255m"));
            assert!(dark.contains("48;2;17;27;37m") && dark.contains("48;2;22;38;51m"));
            for frame in [light, dark] {
                assert!(frame.contains("Review this packet") && frame.contains("draft"));
            }
            assert!(!paint(None).contains("48;2;"));
        }
    }

    #[test]
    fn impact_results_use_the_console_renderer_in_both_palettes_and_monochrome() {
        use airk_core::agent_assist::map::{MapFocus, SessionMap};
        let native = SessionMap {
            schema: "airk.agent.map/1".into(),
            publication: "internal-publication".into(),
            focus: MapFocus::Components,
            files: 3,
            budget_tokens: 1_000,
            approximate_tokens: 80,
            cuts: Vec::new(),
            text: "Service owns the payout queue.\nThe exporter reads the settlement date.".into(),
            settings: None,
        };
        let public = super::super::views::read_summary(
            "session_map",
            &serde_json::to_value(native).unwrap(),
        )
        .unwrap();
        let mut screen = Screen::new(
            "Session map",
            "Coastal Atlas · Codex",
            "Indexed relationships",
            &public,
        );
        screen.side = Some(Region {
            label: "Scope",
            text: "Coastal Atlas\nThree indexed files",
        });
        let destination =
            std::env::var_os("AIRK_HOST_CONSOLE_CAPTURE_DIR").map(std::path::PathBuf::from);
        for (size, columns) in [("narrow", 80), ("normal", 120)] {
            for (mode, theme) in [
                ("dark", Some(Theme::Dark)),
                ("light", Some(Theme::Light)),
                ("monochrome", None),
            ] {
                let (frame, _, _) =
                    layout::frame(&screen, "", 0, columns, 28, theme.is_none(), theme);
                assert!(
                    frame.contains("payout queue"),
                    "{size} {mode} omits the known evidence"
                );
                assert!(frame.contains("Coastal Atlas"));
                assert!(!frame.contains("internal-publication"));
                assert_eq!(frame.contains("48;2;"), theme.is_some());
                if let Some(directory) = &destination {
                    let path = directory.join(format!("console-session-map-{mode}-{size}.vt"));
                    let mut output = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(path)
                        .unwrap();
                    std::io::Write::write_all(&mut output, frame.as_bytes()).unwrap();
                }
            }
        }
    }

    #[test]
    fn idle_refresh_keeps_queued_input_in_order_until_one_run() {
        use std::collections::VecDeque;

        let mut queue: VecDeque<_> = "/exc".chars().map(Input::Character).collect();
        let mut text = String::new();
        let poll = |refresh, text: &mut String, queue: &mut VecDeque<Input>| {
            Event::poll(refresh, Some(text), None, || Ok(queue.pop_front())).unwrap()
        };
        while let Event::Key(Input::Character(ch)) = poll(false, &mut text, &mut queue) {
            text.push(ch);
        }
        assert_eq!(text, "/exc");
        queue.extend("erpt 1".chars().map(Input::Character));
        queue.push_back(Input::Command);
        assert_eq!(poll(true, &mut text, &mut queue), Event::Refresh);
        assert_eq!(text, "/exc");
        let submitted = loop {
            match poll(false, &mut text, &mut queue) {
                Event::Key(Input::Character(ch)) => text.push(ch),
                Event::Run(line) => break line,
                event => panic!("Unexpected input event: {event:?}"),
            }
        };
        assert_eq!(submitted, "/excerpt 1");
        assert!(text.is_empty());
        assert_eq!(poll(true, &mut text, &mut queue), Event::Refresh);
        assert_eq!(poll(false, &mut text, &mut queue), Event::Idle);
    }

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
                let (shown, _, _) = layout::frame(&screen, "command", off, cols, 36, false, None);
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
                let (frame, _, _) =
                    layout::frame(&screen, "draft", offset, cols, 36, false, Some(Theme::Dark));
                for disclosure in [
                    "Full access",
                    "Recording unavailable",
                    "Requests 2",
                    "Confirm Send",
                    "Folder coverage: partial",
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
    fn search_labels_the_folder_and_selected_passage_with_indexed_versions() {
        let page = super::super::search_fixture::page();
        assert!(
            page.binding
                .as_ref()
                .unwrap()
                .coverage()
                .contains(" · Indexed version 1")
        );
        let panels = super::super::views::Panels::search(&page, &Default::default());
        let body = panels.list(0);
        let mut screen = panels.screen("Search", "Coastal Atlas", &body, 0);
        screen.results = Some((&page, 0));

        for columns in [80, 120] {
            let (frame, _, _) = layout::frame(
                &screen,
                "settlement date",
                0,
                columns,
                36,
                false,
                Some(Theme::Dark),
            );
            assert!(
                frame.contains("Selected indexed version 1"),
                "{columns} columns"
            );
            assert!(
                frame.contains("Indexed version 1 · Code"),
                "{columns} columns"
            );
            assert!(
                !frame.to_ascii_lowercase().contains("generation"),
                "{columns} columns"
            );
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
        screen.side = Some(Region {
            label: "Attachment and context",
            text: "",
        });
        screen.side_lines = &lines;
        for cols in [80, 120] {
            let (frame, _, _) = layout::frame(&screen, "", 0, cols, 48, false, Some(Theme::Dark));
            let mut previous = 0;
            for expected in [
                "May be out of date",
                "changed.md",
                "May be out of date · Could not verify",
                "unverified.md",
                "current.md",
            ] {
                let offset = frame[previous..]
                    .find(expected)
                    .unwrap_or_else(|| panic!("{cols} columns: {expected}"));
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
            ("Search", "Coverage: partial", "Run /more"),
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
                "Model download · 1234 bytes · CPU",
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
                            Some(Theme::Dark),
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
                                    && out.contains("Folder coverage: partial")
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
                        Some(Theme::Dark),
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
                        Some(Theme::Dark),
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
        let (frame, _, _) = layout::frame(&screen, data, 0, 80, 36, false, None);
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
            let (frame, _, _) = layout::frame(&screen, "draft", 0, cols, 36, false, None);
            assert_eq!(frame.contains("G┌─ Search scope"), cols >= 120);
            assert!(
                frame.contains("Partial coverage")
                    && frame.contains("two")
                    && frame.contains("three")
            );
            assert!(frame.contains("> draft"));
            assert!(!frame.contains("\u{1b}[31m"));
        }
        let (frame, page, offset) = layout::frame(&screen, "", 99, 80, 9, true, None);
        assert_eq!(page, 1);
        assert_eq!(offset, 6);
        assert!(frame.contains("Rows 7–7 of 7") && frame.contains("four") && frame.contains("> "));
        assert!(!frame.contains('│'));
    }
}

#[test]
fn typing_the_pending_send_code_then_enter_submits_it_once() {
    let challenge = airk_core::identity::Incarnation::from_bytes([7; 16]);
    let mut editor = Editor::default();
    for ch in "SEND 07070707".chars() {
        editor
            .returned
            .edit(&mut editor.composer, &Input::Character(ch));
    }
    let event = Event::poll(false, Some(&mut editor.composer), Some(challenge), || {
        Ok(Some(Input::Enter))
    })
    .unwrap();
    assert_eq!(event, Event::Run("SEND 07070707".into()));
    assert!(editor.composer.is_empty());

    let event = Event::poll(false, Some(&mut editor.composer), Some(challenge), || {
        Ok(Some(Input::Enter))
    })
    .unwrap();
    assert_eq!(event, Event::Key(Input::Enter), "empty Enter still cancels");
}
