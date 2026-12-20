// SPDX-License-Identifier: Apache-2.0
//! Hand one unpublished scoped Search member to the ordinary foreground index CLI.
use super::{
    Chat, Context, ErrorLine, Input, Output, Screen, Terminal, check_output, json_line, owner_error,
};
use airk_core::{
    index_catalog::IndexDefinition,
    service::{ControlMethod, ControlResponse, JobKind, JobState},
};
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn refused(message: &str) -> ErrorLine {
    owner_error("workbench_index_setup_unavailable", message)
}

fn operation(
    control: &Path,
    target: &IndexDefinition,
    args: &[&str],
) -> Result<ControlResponse, ErrorLine> {
    // The fixed sibling CLI has its ordinary indexing authority. No W4
    // credential, shell, command from the index or alternate executable is used.
    let executable =
        std::env::current_exe().map_err(|_| refused("The running AIRK client is unavailable."))?;
    let result = Command::new(executable)
        .arg("--service-runtime-dir")
        .arg(control)
        .arg("--service-project")
        .arg(target.backing.binding.to_string())
        .args(["--output", "json"])
        .args(args)
        .output()
        .map_err(|_| {
            refused("Index management could not start. Check the index before retrying.")
        })?;
    if !result.status.success() {
        let message = String::from_utf8_lossy(&result.stderr);
        return Err(refused(&format!(
            "Index management did not confirm success. Check its current state before retrying.\n{message}"
        )));
    }
    serde_json::from_slice(&result.stdout).map_err(|_| {
        refused(
            "Index management returned an unrecognized result. Check the index before retrying.",
        )
    })
}

impl Chat {
    pub(super) fn reacquire_after_management(
        &mut self,
        selection: &super::Selection,
    ) -> Result<(), ErrorLine> {
        let original = &self
            .search
            .binding
            .as_ref()
            .ok_or_else(super::scope::return_changed)?
            .scope;
        let retained = self.scope.return_selection(original)?;
        let control = super::verified_control_path(selection)?;
        let project = super::project::selected(
            &control,
            self.project.id,
            Some(retained.expected_catalog_revision),
        )?;
        let options = self.kept_options(project.id, retained.index_ids);
        let replacement = Chat::open(
            control,
            selection,
            project,
            options,
            Some((&self.scope, original)),
        )?;
        self.scope.return_selection(original)?;
        self.resume_in(replacement)
    }

    /// Continue this conversation's draft in a fresh window. The preview, the Send
    /// confirmation and the permission answers stay behind.
    fn resume_in(&mut self, mut replacement: Self) -> Result<(), ErrorLine> {
        self.restore_local(&mut replacement)?;
        *self = replacement;
        Ok(())
    }

    fn has_draft(&self) -> bool {
        !self.draft.prompt.is_empty()
            || !self.draft.evidence.is_empty()
            || !self.draft.history.is_empty()
            || self.draft.skill.is_some()
            || !self.edits.removed_evidence.is_empty()
    }

    fn management_target(&mut self, number: usize) -> Result<IndexDefinition, ErrorLine> {
        if self.active.is_some() {
            return Err(refused(
                "Settle the current turn before opening index management.",
            ));
        }
        self.check_search_scope()?;
        let index = number
            .checked_sub(1)
            .and_then(|n| self.search.setup_targets.get(n))
            .ok_or_else(|| {
                refused("Choose the setup number of an unpublished index in the current Search.")
            })?;
        self.scope.index_definition(*index)
    }
}

pub(super) fn management_screen<'a>(
    status: super::terminal::Status<'a>,
    target: &str,
    query: &str,
    body: &'a str,
) -> Screen<'a> {
    let mut screen = Screen::new(
        "Index management",
        status.project,
        "Ordinary index management",
        body,
    );
    screen.status = Some(status);
    screen.disclosures = format!("Management target: {target}\nRetained query: {query}");
    screen.footer = "F2 Confirm typed action  Esc Return to Search  PgUp/PgDn  F10 Exit";
    screen
}

/// Return to Search in a fresh window. A refused return keeps the draft until the
/// person checks again successfully or discards it. False leaves Workbench.
pub(super) fn return_to_search(
    chat: &mut Chat,
    mut reacquire: impl FnMut(&mut Chat) -> Result<(), ErrorLine>,
    mut poll: impl FnMut(&mut Chat, &ErrorLine, &str) -> Result<Option<Input>, ErrorLine>,
) -> Result<bool, ErrorLine> {
    loop {
        let refusal = match reacquire(chat) {
            Ok(()) => return Ok(true),
            Err(error) if super::reconnect::interrupted(&error) || !chat.has_draft() => {
                return Err(error);
            }
            Err(error) => error,
        };
        let mut input = String::new();
        loop {
            let Some(key) = poll(chat, &refusal, &input)? else {
                continue;
            };
            match key {
                Input::Character(ch) if ch.is_ascii_alphabetic() && input.len() < 8 => {
                    input.push(ch);
                }
                Input::Backspace => {
                    input.pop();
                }
                Input::Quit => return Ok(false),
                Input::Clear => break,
                Input::Enter | Input::Command if input == "back" => break,
                Input::Command if input == "discard" => return Err(refusal),
                Input::Command => input.clear(),
                _ => {}
            }
        }
    }
}

/// Show the kept draft with the question, and read one key.
pub(super) fn ask_about_draft(
    chat: &mut Chat,
    terminal: &mut Terminal,
    refusal: &ErrorLine,
    input: &str,
    scroll: &mut usize,
) -> Result<Option<Input>, ErrorLine> {
    // A lost service goes to reconnect, which keeps the draft as well.
    if let Err(error) = chat.renew()
        && super::reconnect::interrupted(&error)
    {
        return Err(error);
    }
    let body = kept_draft_text(chat, refusal);
    let mut screen = Screen::new("Return to Search", &chat.project.name, "Draft kept", &body);
    screen.footer = "F2 Confirm typed action  Esc Check again  PgUp/PgDn  F10 Exit";
    let (page, start) = terminal.paint(&screen, input, *scroll)?;
    *scroll = start;
    Ok(match terminal.read()? {
        Some(Input::PageUp) => {
            *scroll = start.saturating_sub(page);
            None
        }
        Some(Input::PageDown) => {
            *scroll = start.saturating_add(page);
            None
        }
        key => key,
    })
}

fn kept_draft_text(chat: &Chat, refusal: &ErrorLine) -> String {
    let mut text = format!(
        "{}\n\nYour draft is still here. It belongs to the earlier selection.\n\nType back to check the project again.\nType discard and press F2 to discard the draft and close Workbench.\n\nMessage\n{}",
        refusal.message,
        if chat.draft.prompt.is_empty() {
            "No message"
        } else {
            &chat.draft.prompt
        }
    );
    for (index, item) in chat.edits.evidence(&chat.draft).enumerate() {
        let origin = super::views::evidence_origin(item);
        text.push_str(&format!("\n\nEvidence {} · {origin}", index + 1));
    }
    text
}

pub(super) fn open(
    chat: &mut Chat,
    terminal: &mut Terminal,
    line: &str,
    cx: &mut Context,
) -> Result<bool, ErrorLine> {
    let number = line
        .strip_prefix("/index-setup")
        .and_then(|arg| arg.trim().parse::<usize>().ok())
        .ok_or_else(|| {
            refused("Use /index-setup followed by the number shown beside the unpublished index.")
        })?;
    let target = chat.management_target(number)?;
    let control = chat
        .scope
        .authority()
        .root
        .ok_or_else(|| refused("The service is unavailable."))?
        .to_owned();
    let header = format!("Opens index management for {}", target.name);
    let mut input = String::new();
    let mut scroll: usize = 0;
    let mut message = String::new();
    let mut job = None;
    let mut closed = false;
    let mut poll = Instant::now();
    loop {
        chat.renew()?;
        if let Some(id) = job
            && Instant::now() >= poll
        {
            poll = Instant::now() + Duration::from_millis(500);
            match chat.scope.request(ControlMethod::Job { id })? {
                ControlResponse::Job { job: current }
                    if current.id == id
                        && current.project == target.backing.binding
                        && current.kind == JobKind::Index =>
                {
                    if current.state == JobState::Succeeded {
                        return Ok(true);
                    }
                    message = match current.state {
                        JobState::Pending => "Indexing is queued.",
                        JobState::Running => "Indexing is in progress.",
                        JobState::Succeeded => unreachable!("A completed job returns to Search"),
                        JobState::Failed => "Indexing failed. Review the index in Management.",
                        JobState::Canceled => "Indexing was canceled. You can queue it again.",
                    }
                    .into();
                }
                other => return Err(crate::service::refusal(&other)),
            }
        }
        let body = format!(
            "{header}\n\nResume indexing\nQueue reindex\n\nType resume or queue and press F2 to confirm that action.\nType back to return to Search.\n\n{message}"
        );
        let screen = management_screen(
            chat.terminal_status(),
            &target.name,
            &chat.search.query,
            &body,
        );
        let (page, start) = terminal.paint(&screen, &input, scroll)?;
        scroll = start;
        let Some(key) = terminal.read()? else {
            continue;
        };
        match key {
            Input::Character(ch) if ch.is_ascii_alphabetic() && input.len() < 8 => input.push(ch),
            Input::Backspace => {
                input.pop();
            }
            Input::PageUp => scroll = scroll.saturating_sub(page),
            Input::PageDown => scroll = scroll.saturating_add(page),
            Input::Clear => return Ok(true),
            Input::Quit => return Ok(false),
            Input::Enter if input == "back" => return Ok(true),
            Input::Command => {
                let action = std::mem::take(&mut input);
                if action == "back" {
                    return Ok(true);
                }
                let args = match action.as_str() {
                    "resume" if job.is_none() && !closed => ["index", "resume"].as_slice(),
                    "queue" if job.is_none() && !closed => ["index"].as_slice(),
                    _ => {
                        message = "Confirm one of the displayed actions.".into();
                        continue;
                    }
                };
                let pending = if action == "resume" {
                    "Resuming indexing…"
                } else {
                    "Queueing index build…"
                };
                terminal.paint(
                    &management_screen(
                        chat.terminal_status(),
                        &target.name,
                        &chat.search.query,
                        pending,
                    ),
                    &input,
                    0,
                )?;
                let checked = chat.management_target(number).and_then(|observed| {
                    if observed == target {
                        operation(&control, &target, args)
                    } else {
                        Err(refused(
                            "The index changed. Return to Search before opening management.",
                        ))
                    }
                });
                let response = match checked {
                    Ok(response) => response,
                    Err(error) => {
                        if cx.output == Output::Json {
                            check_output(json_line(cx, &error))?;
                        }
                        message = format!(
                            "{}\nType back to reacquire the project and its query.",
                            error.message
                        );
                        closed = true;
                        continue;
                    }
                };
                if cx.output == Output::Json {
                    check_output(json_line(cx, &response))?;
                }
                match response {
                    ControlResponse::Registered { project }
                        if action == "resume"
                            && project.registration.binding == target.backing.binding
                            && !project.paused =>
                    {
                        message = "Indexing resumed. Type queue to submit the index job.".into();
                    }
                    ControlResponse::Job { job: issued }
                        if action == "queue"
                            && issued.project == target.backing.binding
                            && issued.kind == JobKind::Index =>
                    {
                        job = Some(issued.id);
                        message = "Indexing is queued.".into();
                    }
                    other => return Err(crate::service::refusal(&other)),
                }
            }
            _ => {}
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::{WorkbenchTurnCursor, test_chat::console_with_active_turn};
    use super::*;
    use crate::workbench::ConsoleEditMode;
    use airk_core::{
        identity::Incarnation,
        workbench_packet::{EvidenceDraft, ScreenOperation},
    };

    fn chat(root: &Path) -> Chat {
        let seed = Incarnation::from_bytes([1; 16]);
        let cursor = WorkbenchTurnCursor {
            owner_id: seed,
            conversation_id: seed,
            click_id: seed,
            sequence: 0,
        };
        let mut chat = console_with_active_turn(root, &cursor, seed);
        chat.active = None;
        chat.draft.prompt.clear();
        chat
    }

    fn evidence(chat: &Chat, byte: u8, text: &str) -> EvidenceDraft {
        EvidenceDraft::screen(
            Incarnation::from_bytes([byte; 16]),
            ScreenOperation::SessionMap,
            chat.draft.read_scope_id,
            text.into(),
        )
        .unwrap()
    }

    fn with_draft(root: &Path) -> Chat {
        let mut past = chat(root);
        past.draft.prompt = "Compare the two settlement exports".into();
        past.draft.evidence = vec![evidence(&past, 45, "The exporter reads the queue.")];
        past.edits
            .removed_evidence
            .push_back(evidence(&past, 46, "A separate fixture."));
        past.search.query = "settlement date".into();
        past.confirmation = Some(Incarnation::from_bytes([7; 16]));
        past
    }

    #[test]
    fn back_on_an_unchanged_scope_keeps_the_message_its_evidence_and_no_approval() {
        let root = tempfile::tempdir().unwrap();
        let mut past = with_draft(root.path());
        let returned = return_to_search(
            &mut past,
            |chat_before| {
                let mut fresh = chat(root.path());
                fresh.mode = chat_before.mode;
                fresh.conversation = Incarnation::from_bytes([6; 16]);
                chat_before.resume_in(fresh)
            },
            |_, _, _| panic!("an unchanged scope asks nothing"),
        )
        .unwrap();
        assert!(returned);
        assert_eq!(past.conversation, Incarnation::from_bytes([6; 16]));
        assert_eq!(past.draft.prompt, "Compare the two settlement exports");
        assert_eq!(past.draft.evidence.len(), 1);
        assert_eq!(past.edits.removed_evidence.len(), 1);
        assert_eq!(past.search.query, "settlement date");
        assert_eq!(past.mode, Some(ConsoleEditMode::ReadOnly));
        assert!(past.review.is_none() && past.confirmation.is_none());
    }

    #[test]
    fn a_changed_scope_keeps_the_draft_until_the_person_discards_it() {
        let root = tempfile::tempdir().unwrap();
        for (keys, checks, outcome) in [
            // Only the whole word with F2 discards. Enter alone does not.
            (
                vec!["no", "\r", "\t", "discard", "\r", "\t"],
                1,
                "discarded",
            ),
            (vec!["back", "\t"], 2, "returned"),
            (vec!["\u{1b}"], 2, "returned"),
            (vec!["quit"], 1, "left"),
        ] {
            let mut past = with_draft(root.path());
            let mut keys = keys
                .into_iter()
                .flat_map(|step| match step {
                    "\r" => vec![Input::Enter],
                    "\t" => vec![Input::Command],
                    "\u{1b}" => vec![Input::Clear],
                    "quit" => vec![Input::Quit],
                    text => text.chars().map(Input::Character).collect(),
                })
                .collect::<Vec<_>>()
                .into_iter();
            let mut tried = 0;
            let result = return_to_search(
                &mut past,
                |chat_before| {
                    tried += 1;
                    if tried == 1 {
                        Err(super::super::scope::return_changed())
                    } else {
                        chat_before.resume_in(chat(root.path()))
                    }
                },
                |chat, refusal, _| {
                    let text = kept_draft_text(chat, refusal);
                    for part in [
                        refusal.message.as_str(),
                        "Your draft is still here.",
                        "Type discard and press F2 to discard the draft and close Workbench.",
                        "Compare the two settlement exports",
                        "Evidence 2 · Session map",
                    ] {
                        assert!(text.contains(part), "{part} missing from {text}");
                    }
                    Ok(Some(keys.next().expect("the question was answered")))
                },
            );
            assert_eq!(tried, checks, "{outcome}");
            match outcome {
                "discarded" => assert_eq!(result.unwrap_err().code, "workbench_scope_changed"),
                "returned" => {
                    assert!(result.unwrap());
                    assert_eq!(past.draft.prompt, "Compare the two settlement exports");
                    assert_eq!(past.draft.evidence.len(), 1);
                }
                _ => assert!(!result.unwrap()),
            }
        }
    }

    #[test]
    fn a_return_without_a_draft_or_with_a_lost_connection_asks_nothing() {
        let root = tempfile::tempdir().unwrap();
        for (mut past, error) in [
            (chat(root.path()), super::super::scope::return_changed()),
            (
                with_draft(root.path()),
                owner_error("service_unavailable", "The service stopped."),
            ),
        ] {
            let result = return_to_search(
                &mut past,
                |_| Err(error.clone()),
                |_, _, _| panic!("there is nothing to ask"),
            );
            assert_eq!(result.unwrap_err().code, error.code);
        }
    }
}
