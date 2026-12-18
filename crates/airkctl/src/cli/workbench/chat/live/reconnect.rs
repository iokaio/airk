// SPDX-License-Identifier: Apache-2.0
//! Re-admit a disconnected terminal window while preserving local edits and focus.
use super::{Chat, Context, ErrorLine, Input, Screen, Selection, Terminal, terminal::Editor};
use crate::workbench::ConsoleOptions;
use airk_core::{
    index_catalog::{IndexId, QueryProjectId},
    service::WindowConnectionClass as Class,
};
use std::time::{Duration, Instant};

const CONNECTING: &str = "Lost connection to the Workbench service · reconnecting…";
const FAILED: &str = "Couldn't reconnect. Your draft is kept; press R to retry or Ctrl+Q to quit";
const INVALID: &str = "Workbench protocol error. The owner reply could not be verified. Your draft is kept. Press R to reopen or Ctrl+Q to quit.";
const BACKOFF: [Duration; 2] = [Duration::from_millis(200), Duration::from_millis(600)];

pub(super) fn drop_class(error: &ErrorLine) -> Option<Class> {
    match error.code.as_str() {
        "workbench_terminal_owner_lost" | "workbench_send_outcome_unknown" => {
            Some(Class::OwnerChannelDisconnected)
        }
        "service_unavailable"
        | "service_channel_disconnected"
        | "service_instance_changed"
        | "window_unknown" => Some(Class::ServiceChannelDisconnected),
        _ => None,
    }
}

pub(super) fn protocol_error(error: &ErrorLine) -> bool {
    matches!(
        error.code.as_str(),
        "workbench_terminal_owner_unverified" | crate::workbench::broker::PROTOCOL
    )
}

pub(super) fn interrupted(error: &ErrorLine) -> bool {
    drop_class(error).is_some() || protocol_error(error)
}

fn recover<T>(
    mut manual_notice: Option<&'static str>,
    editor: &mut Editor,
    now: impl Fn() -> Instant,
    mut poll: impl FnMut(&str, &str) -> Result<Option<Input>, ErrorLine>,
    mut attempt: impl FnMut() -> Result<T, ErrorLine>,
) -> Result<Option<T>, ErrorLine> {
    let mut tries = 0;
    let mut due = now();
    let mut stop_pressed = false;
    loop {
        let mut notice = manual_notice.unwrap_or(CONNECTING).to_owned();
        for (shown, text) in [
            (stop_pressed, super::terminal::STOP_OFFLINE),
            (editor.idle_exit.armed(now()), super::terminal::EXIT_NOTICE),
        ] {
            if shown {
                notice.push('\n');
                notice.push_str(text);
            }
        }
        match poll(&notice, editor.visible())? {
            Some(Input::Interrupt) => {
                if editor.idle_exit.press(now()) {
                    return Ok(None);
                }
                continue;
            }
            Some(Input::Character('r' | 'R')) if manual_notice.is_some() => {
                manual_notice = None;
                tries = 0;
                due = now();
            }
            Some(key) => {
                stop_pressed |= matches!(key, Input::Stop);
                if !editor.edit_offline(key) {
                    return Ok(None);
                }
            }
            None => {}
        }
        if manual_notice.is_none() && now() >= due {
            match attempt() {
                Ok(value) => {
                    editor.resuming = true;
                    return Ok(Some(value));
                }
                Err(error) if protocol_error(&error) => manual_notice = Some(INVALID),
                Err(_) => match BACKOFF.get(tries) {
                    Some(delay) => {
                        due = now() + *delay;
                        tries += 1;
                    }
                    None => manual_notice = Some(FAILED),
                },
            }
        }
    }
}

pub(super) fn reconnect<T>(
    terminal: &mut Terminal,
    editor: &mut Editor,
    cause: &ErrorLine,
    unknown: bool,
    attempt: impl FnMut() -> Result<T, ErrorLine>,
) -> Result<Option<T>, ErrorLine> {
    recover(
        protocol_error(cause).then_some(INVALID),
        editor,
        Instant::now,
        |notice, text| {
            let mut screen = Screen::new("Connection", "Workbench", "Connection", notice);
            if unknown {
                screen.disclosures =
                    "The interrupted turn outcome is unknown. Check it before sending again."
                        .into();
            }
            terminal.paint(&screen, text, 0)?;
            terminal.read()
        },
        attempt,
    )
}

impl Chat {
    pub(super) fn run(
        &mut self,
        cx: &mut Context,
        terminal: &mut Terminal,
        selection: &Selection,
        editor: &mut Editor,
    ) -> Result<(), ErrorLine> {
        let mut restored = None;
        loop {
            let error = match self.connected(cx, terminal, selection, editor, restored) {
                Ok(()) => return Ok(()),
                Err(error) => error,
            };
            if !interrupted(&error) {
                return Err(error);
            }
            if protocol_error(&error) && cx.output == super::Output::Json {
                super::check_output(super::json_line(cx, &error))?;
            }
            let unknown = self.active.is_some() || error.code == "workbench_send_outcome_unknown";
            self.review = None;
            self.confirmation = None;
            // A disconnected service can receive its advisory on the newly admitted window.
            // If an owner-only drop can reach the old window, report there once.
            let report_on_reopen = drop_class(&error).filter(|&class| {
                class == Class::ServiceChannelDisconnected
                    || self
                        .scope
                        .report_connection(Some(class))
                        .is_err_and(|error| {
                            matches!(
                                error.code.as_str(),
                                "window_unknown"
                                    | "service_instance_changed"
                                    | "service_unavailable"
                            )
                        })
            });
            let replacement =
                reconnect(terminal, editor, &error, unknown, || self.reopen(selection))?;
            let Some(mut fresh) = replacement else {
                return Ok(());
            };
            // Report once on the admitted window; a lost acknowledgement is never replayed.
            if let Some(class) = report_on_reopen {
                let _ = fresh.scope.report_connection(Some(class));
            }
            self.restore_local(&mut fresh)?;
            let permission = fresh.permission_after(self.edit_mode());
            *self = fresh;
            #[cfg(all(windows, debug_assertions, feature = "test-support"))]
            crate::workbench::reconnect_gate().map_err(|error| {
                super::owner_error("fixture_observation_failed", &error.to_string())
            })?;
            restored = Some((unknown, permission));
        }
    }

    /// The choices of this conversation, for a window that replaces it. The fresh
    /// policy decides what the kept permission allows.
    pub(super) fn kept_options(
        &self,
        project: QueryProjectId,
        index: Vec<IndexId>,
    ) -> ConsoleOptions {
        ConsoleOptions {
            console: true,
            web: false,
            project: Some(project),
            index,
            // An empty retained ID keeps this window in Search only.
            adapter: Some(self.adapter.clone()),
            edit_mode: self.mode,
        }
    }

    fn reopen(&self, selection: &Selection) -> Result<Self, ErrorLine> {
        let control = super::window_control_path(selection)?;
        let project = super::project::selected(&control, self.project.id, None)?;
        let original = self.scope.live_reconnect_scope(&control)?;
        let options = self.kept_options(project.id, self.indexes.clone());
        let fresh = Self::open(
            control,
            selection,
            project,
            options,
            original.as_ref().map(|scope| (&self.scope, scope)),
        )?;
        if fresh.draft.read_scope_id != self.draft.read_scope_id
            || fresh.draft.destination != self.draft.destination
        {
            return Err(super::scope::return_changed());
        }
        Ok(fresh)
    }

    pub(super) fn restore_local(&mut self, fresh: &mut Self) -> Result<(), ErrorLine> {
        if self.draft.read_scope_id != fresh.draft.read_scope_id
            || self.draft.destination != fresh.draft.destination
        {
            return Err(super::scope::return_changed());
        }
        let revision = fresh.draft.revision;
        fresh.draft = self.draft.clone();
        fresh.draft.revision = revision;
        fresh.edits = std::mem::take(&mut self.edits);
        fresh.search.query.clone_from(&self.search.query);
        fresh.search_scoring_disabled = self.search_scoring_disabled;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn reconnect_edits_the_focused_field_and_only_a_fresh_run_submits() {
        use crate::cli::workbench::chat::live::terminal::Event;
        for palette in [false, true] {
            let mut editor = Editor {
                composer: if palette { "retained draft" } else { "/exc" }.into(),
                filter: palette.then(|| "/exc".to_owned()),
                ..Default::default()
            };
            let mut keys = [
                Input::Character('e'),
                Input::Command,
                Input::Send,
                Input::Character('é'),
                Input::Backspace,
                Input::Character('r'),
            ]
            .into_iter()
            .peekable();
            let start = Instant::now();
            let due = Cell::new(start);
            let attempts = Cell::new(0);
            let reopened = recover(
                None,
                &mut editor,
                || due.get(),
                |notice, text| {
                    assert_eq!(notice, CONNECTING);
                    assert!(text.starts_with("/exc"));
                    let key = keys.next().expect("reconnect should have completed");
                    if keys.peek().is_none() {
                        due.set(start + Duration::from_secs(1));
                    }
                    Ok(Some(key))
                },
                || {
                    attempts.set(attempts.get() + 1);
                    if attempts.get() == 1 {
                        Err(super::super::channel_lost())
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
            assert_eq!(reopened, Some(()));
            assert!(editor.resuming);
            assert_eq!(editor.visible(), "/excer");

            // These events arrived while the new window was being admitted.
            let mut queued = [
                Input::Character('p'),
                Input::Paste {
                    text: "t 1".into(),
                    limited: false,
                },
                Input::Command,
                Input::Send,
                Input::Enter,
                Input::Preview,
            ]
            .into_iter();
            assert!(editor.drain_offline(|| Ok(queued.next())).unwrap());
            assert_eq!(editor.visible(), "/excerpt 1");
            assert_eq!(editor.filter.is_some(), palette);
            if palette {
                assert_eq!(editor.composer, "retained draft");
            } else {
                assert_eq!(
                    Event::poll(false, Some(&mut editor.composer), None, || Ok(None)).unwrap(),
                    Event::Idle
                );
                assert_eq!(
                    Event::poll(false, Some(&mut editor.composer), None, || Ok(Some(
                        Input::Command
                    )))
                    .unwrap(),
                    Event::Run("/excerpt 1".into())
                );
                assert!(editor.composer.is_empty());
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn search_only_reconnect_retains_the_draft_and_the_unsent_composer() {
        use super::super::{WorkbenchTurnCursor, test_chat::console_with_active_turn};
        use airk_core::identity::Incarnation;

        let root = tempfile::tempdir().unwrap();
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut past =
            console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
        past.active = None;
        past.adapter.clear();
        past.draft.destination = "Search only".into();
        past.draft.prompt = "Keep the indexed orchard notes".into();
        let mut editor = Editor {
            composer: "Unsent extra detail".into(),
            ..Default::default()
        };
        let mut fresh = recover(
            None,
            &mut editor,
            Instant::now,
            |_, shown| {
                assert_eq!(shown, "Unsent extra detail");
                Ok(None)
            },
            || {
                let mut fresh = console_with_active_turn(
                    root.path(),
                    &cursor,
                    Incarnation::from_bytes([6; 16]),
                );
                fresh.active = None;
                fresh.adapter.clear();
                fresh.draft.destination = "Search only".into();
                fresh.draft.prompt.clear();
                Ok(fresh)
            },
        )
        .unwrap()
        .unwrap();
        past.restore_local(&mut fresh).unwrap();
        assert!(fresh.adapter.is_empty());
        assert_eq!(fresh.draft.destination, "Search only");
        assert_eq!(fresh.draft.prompt, "Keep the indexed orchard notes");
        assert_eq!(editor.composer, "Unsent extra detail");
        assert!(editor.resuming);
    }

    #[test]
    fn owner_protocol_errors_keep_the_draft_for_manual_reopen_without_a_drop_report() {
        let error = super::super::owner_error(crate::workbench::broker::PROTOCOL, "invalid reply");
        assert!(interrupted(&error));
        assert!(drop_class(&error).is_none());
        let draft = String::from("local draft");
        let mut keys = [Input::Send, Input::Command, Input::Character('R')].into_iter();
        let attempts = Cell::new(0);
        let recovered = recover(
            protocol_error(&error).then_some(INVALID),
            &mut Editor::default(),
            Instant::now,
            |notice, _| {
                assert_eq!(notice, INVALID);
                assert_eq!(attempts.get(), 0);
                Ok(Some(keys.next().unwrap()))
            },
            || {
                attempts.set(attempts.get() + 1);
                Ok(draft.as_str())
            },
        )
        .unwrap();
        assert_eq!(attempts.get(), 1);
        assert_eq!(recovered, Some("local draft"));

        let mut notices = Vec::new();
        let result = recover(
            None,
            &mut Editor::default(),
            Instant::now,
            |notice, _| {
                notices.push(notice.to_owned());
                Ok((notice == INVALID).then_some(Input::Quit))
            },
            || -> Result<(), ErrorLine> { Err(error.clone()) },
        )
        .unwrap();
        assert_eq!(notices, [CONNECTING, INVALID]);
        assert!(result.is_none());
    }

    #[test]
    fn f8_while_disconnected_keeps_the_draft_explains_itself_and_is_never_sent_later() {
        let clock = Instant::now();
        for palette in [false, true] {
            let mut editor = Editor {
                composer: "unsent review".into(),
                filter: palette.then(|| "exc".to_owned()),
                ..Default::default()
            };
            let polls = Cell::new(0);
            let mut notices = Vec::new();
            let reopened = recover(
                None,
                &mut editor,
                || clock + Duration::from_secs(polls.get()),
                |notice, _| {
                    notices.push(notice.to_owned());
                    polls.set(polls.get() + 1);
                    Ok((polls.get() == 1).then_some(Input::Stop))
                },
                || {
                    if polls.get() < 3 {
                        Err(super::super::channel_lost())
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
            assert_eq!(reopened, Some(()), "F8 must not end the session");
            assert_eq!(notices[0], CONNECTING);
            let explained =
                format!("{CONNECTING}\nA running turn cannot be stopped until AIRK reconnects.");
            assert_eq!(notices[1..], [explained.clone(), explained]);

            // An F8 that arrives while the new window is admitted is dropped as well.
            let mut queued = [Input::Stop, Input::Character('!')].into_iter();
            assert!(editor.drain_offline(|| Ok(queued.next())).unwrap());
            let (composer, filter) = if palette {
                ("unsent review", Some("exc!"))
            } else {
                ("unsent review!", None)
            };
            assert_eq!(editor.composer, composer);
            assert_eq!(editor.filter.as_deref(), filter);
        }
    }

    #[test]
    fn failed_reconnect_keeps_the_draft_until_retry_or_quit_and_never_replays_input() {
        let clock = Instant::now();
        let tick = Cell::new(0);
        let attempts = Cell::new(0);
        let mut manual_polls = 0;
        let draft = String::from("unsent review");
        let result = recover(
            None,
            &mut Editor::default(),
            || clock + Duration::from_secs(tick.get()),
            |notice, _| {
                tick.set(tick.get() + 1);
                if notice == FAILED {
                    manual_polls += 1;
                    return Ok(Some(if manual_polls == 1 {
                        Input::Command
                    } else {
                        Input::Character('R')
                    }));
                }
                assert_eq!(notice, CONNECTING);
                Ok(Some(Input::Send))
            },
            || {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 4 {
                    Ok(draft.as_str())
                } else {
                    Err(super::super::channel_lost())
                }
            },
        )
        .unwrap();
        assert_eq!(result, Some("unsent review"));
        assert_eq!((attempts.get(), manual_polls), (4, 2));
        let mut key = Some(Input::Quit);
        let quit = recover(
            None,
            &mut Editor::default(),
            Instant::now,
            |_, _| Ok(key.take()),
            || -> Result<(), ErrorLine> { panic!("quit must not reconnect") },
        )
        .unwrap();
        assert!(quit.is_none());
        for code in [
            "service_transport",
            "service_rebind_required",
            "workbench_terminal_owner_unverified",
        ] {
            assert_eq!(
                drop_class(&super::super::owner_error(code, "invalid")),
                None
            );
        }
        assert_eq!(
            drop_class(&super::super::owner_error(
                "service_channel_disconnected",
                "closed"
            )),
            Some(Class::ServiceChannelDisconnected)
        );
        assert_eq!(
            drop_class(&super::super::channel_lost()),
            Some(Class::OwnerChannelDisconnected)
        );
        assert_eq!(
            drop_class(&super::super::owner_error(
                crate::workbench::broker::BUSY,
                "busy"
            )),
            None
        );
    }
}
