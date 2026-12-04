// SPDX-License-Identifier: Apache-2.0
//! Re-admit a disconnected terminal window. Only the local composer survives.
use super::{Chat, Context, ErrorLine, Input, Screen, Selection, Terminal};
use crate::workbench::{ConsoleEditMode, ConsoleOptions};
use airk_core::service::WindowConnectionClass as Class;
use std::time::{Duration, Instant};

const CONNECTING: &str = "Lost connection to the Workbench service · reconnecting…";
const FAILED: &str = "Couldn't reconnect. Your draft is kept; press R to retry or Ctrl+C to quit";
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

fn recover<T>(
    now: impl Fn() -> Instant,
    mut poll: impl FnMut(&str) -> Result<Option<Input>, ErrorLine>,
    mut attempt: impl FnMut() -> Result<T, ErrorLine>,
) -> Result<Option<T>, ErrorLine> {
    let mut tries = 0;
    let mut due = now();
    loop {
        let manual = tries > BACKOFF.len();
        match poll(if manual { FAILED } else { CONNECTING })? {
            Some(Input::Quit | Input::Stop) => return Ok(None),
            Some(Input::Character('r' | 'R')) if manual => {
                tries = 0;
                due = now();
            }
            _ => {}
        }
        if tries <= BACKOFF.len() && now() >= due {
            if let Ok(value) = attempt() {
                return Ok(Some(value));
            }
            if let Some(delay) = BACKOFF.get(tries) {
                due = now() + *delay;
            }
            tries += 1;
        }
    }
}

pub(super) fn reconnect<T>(
    terminal: &mut Terminal,
    unknown: bool,
    attempt: impl FnMut() -> Result<T, ErrorLine>,
) -> Result<Option<T>, ErrorLine> {
    recover(
        Instant::now,
        |notice| {
            let mut screen = Screen::new("Connection", "Workbench", "Connection", notice);
            if unknown {
                screen.disclosures =
                    "The interrupted turn outcome is unknown. Check it before sending again."
                        .into();
            }
            terminal.paint(&screen, "", 0)?;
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
        mode: Option<ConsoleEditMode>,
    ) -> Result<(), ErrorLine> {
        let mut input = String::new();
        let mut restored = None;
        loop {
            let error = match self.connected(cx, terminal, selection, mode, &mut input, restored) {
                Ok(()) => return Ok(()),
                Err(error) => error,
            };
            let Some(class) = drop_class(&error) else {
                return Err(error);
            };
            let unknown = self.active.is_some() || error.code == "workbench_send_outcome_unknown";
            self.review = None;
            self.confirmation = None;
            self.scoring_confirmation = None;
            // A disconnected service can receive its advisory on the newly admitted window.
            // If an owner-only drop can reach the old window, report there once.
            let report_on_reopen = class == Class::ServiceChannelDisconnected
                || self
                    .scope
                    .report_connection(Some(class))
                    .is_err_and(|error| {
                        matches!(
                            error.code.as_str(),
                            "window_unknown" | "service_instance_changed" | "service_unavailable"
                        )
                    });
            let replacement = reconnect(terminal, unknown, || self.reopen(selection, mode))?;
            let Some(mut fresh) = replacement else {
                return Ok(());
            };
            // Report once on the admitted window; a lost acknowledgement is never replayed.
            if report_on_reopen {
                let _ = fresh.scope.report_connection(Some(class));
            }
            self.restore_local(&mut fresh)?;
            *self = fresh;
            restored = Some(unknown);
        }
    }

    fn reopen(
        &self,
        selection: &Selection,
        mode: Option<ConsoleEditMode>,
    ) -> Result<Self, ErrorLine> {
        let control = super::window_control_path(selection)?;
        let project = super::project::selected(&control, self.project.id, None)?;
        let original = self.scope.live_reconnect_scope(&control)?;
        let options = ConsoleOptions {
            console: true,
            web: false,
            project: Some(project.id),
            index: self.indexes.clone(),
            adapter: Some(self.adapter.clone()),
            edit_mode: mode,
        };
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
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn failed_reconnect_keeps_the_draft_until_retry_or_quit_and_never_replays_input() {
        let clock = Instant::now();
        let tick = Cell::new(0);
        let attempts = Cell::new(0);
        let mut manual_polls = 0;
        let draft = String::from("unsent review");
        let result = recover(
            || clock + Duration::from_secs(tick.get()),
            |notice| {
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
        for key in [Input::Quit, Input::Stop] {
            let mut key = Some(key);
            let quit = recover(
                Instant::now,
                |_| Ok(key.take()),
                || -> Result<(), ErrorLine> { panic!("quit must not reconnect") },
            )
            .unwrap();
            assert!(quit.is_none());
        }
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
