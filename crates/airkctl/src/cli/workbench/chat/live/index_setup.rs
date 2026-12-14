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
        mode: Option<crate::workbench::ConsoleEditMode>,
    ) -> Result<(), ErrorLine> {
        let original = &self
            .search
            .binding
            .as_ref()
            .ok_or_else(super::scope::return_changed)?
            .scope;
        let retained = self.scope.return_selection(original)?;
        let control = super::window_control_path(selection)?;
        let project = super::project::selected(
            &control,
            self.project.id,
            Some(retained.expected_catalog_revision),
        )?;
        let options = crate::workbench::ConsoleOptions {
            console: true,
            web: false,
            project: Some(project.id),
            index: retained.index_ids,
            // Keep Search only if the prior window had no selected agent.
            adapter: Some(self.adapter.clone()),
            edit_mode: mode,
        };
        let replacement = Chat::open(
            control,
            selection,
            project,
            options,
            Some((&self.scope, original)),
        )?;
        self.scope.return_selection(original)?;
        *self = replacement;
        Ok(())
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
