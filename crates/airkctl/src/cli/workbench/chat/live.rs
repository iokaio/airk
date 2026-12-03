// SPDX-License-Identifier: Apache-2.0
//! The foreground terminal owns the reviewed preview and the human Send.

mod link;
mod scope;

use super::{
    Context, ErrorLine, ExitClass, Incarnation, Selection, TurnDraft, TurnOutcome,
    draft::{self, Action, DraftEdits},
    fail, feedback, id, read_line, usage,
};
use crate::{
    contract::workbench_owner::{
        WorkbenchBilling, WorkbenchOwnerOutcome as Outcome, WorkbenchOwnerRequest as Request,
        WorkbenchPrepareTurn, WorkbenchSendTurn,
    },
    workbench::ChatOptions,
};
use airk_core::{
    combined_reads::SelectedScopeObservation,
    service_events::workbench_lifecycle::{
        WorkbenchOwnerEvent, WorkbenchStopStatus, WorkbenchTurnCursor, WorkbenchTurnPhase,
        WorkbenchTurnSnapshot,
    },
    workbench_admission::{
        EditMode, History, TurnKind, WorkbenchAdmissionBinding, WorkbenchAdmissionControl,
    },
    workbench_packet::{TurnRequest, TurnResult},
};
use link::{Owner, owner_lost};
use scope::Scope;
use serde_json::{Map, value::to_raw_value};
use std::{
    io::{self, IsTerminal},
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    thread,
    time::Duration,
};

use super::super::super::{Output, VERSION, json_line, window_control};

const TICK: Duration = Duration::from_millis(125);
const COMMANDS: &str = "/preview  /send  /stop\n/permission <id> <choice>  /search <query>  /help [topic]  /feedback  /exit";

struct Review {
    packet: Box<TurnRequest>,
    scope: SelectedScopeObservation,
    binding: WorkbenchAdmissionBinding,
}

struct Active {
    click: Incarnation,
    packet: Incarnation,
    cursor: Option<WorkbenchTurnCursor>,
}

struct Chat {
    owner: Owner,
    scope: Scope,
    conversation: Incarnation,
    draft: TurnDraft,
    edits: DraftEdits,
    options: ChatOptions,
    working_directory: String,
    review: Option<Review>,
    confirmation: Option<Incarnation>,
    active: Option<Active>,
}

pub(super) fn run(cx: &mut Context, selection: Selection, options: ChatOptions) -> u8 {
    // A redirected output may carry JSON. The preview and confirmation
    // still need a visible, live console on the interactive lane.
    if !io::stderr().is_terminal() {
        return usage(cx, "live chat requires terminal input and diagnostics");
    }
    let control = match window_control(cx, &selection) {
        Ok(path) => path,
        Err(code) => return code,
    };
    let mut chat = match Chat::open(control, &selection, options) {
        Ok(chat) => chat,
        Err(error) => return fail(cx, &error),
    };
    match chat.run(cx) {
        Ok(()) => ExitClass::Success.code(),
        Err(error) => fail(cx, &error),
    }
}

impl Chat {
    fn open(
        control: std::path::PathBuf,
        selection: &Selection,
        options: ChatOptions,
    ) -> Result<Self, ErrorLine> {
        let project = options.project.ok_or_else(|| {
            owner_error(
                "workbench_scope_unavailable",
                "Select a catalog Project and its included indexes.",
            )
        })?;
        let working_directory = selection
            .root
            .canonicalize()
            .ok()
            .filter(|path| path.is_dir())
            .and_then(|path| path.to_str().map(str::to_owned))
            .ok_or_else(|| {
                owner_error(
                    "workbench_route_unavailable",
                    "The intended working folder is unavailable.",
                )
            })?;
        let scope = Scope::open(control, project, options.index.clone())?;
        let observed = scope.observe()?;
        let owner = Owner::open(&scope)?;
        let clients = crate::workbench::client_routes();
        let mode = options.edit_mode.into();
        let client = clients
            .into_iter()
            .find(|client| {
                client.adapter_id == options.adapter
                    && client.available
                    && client.edit_modes.contains(&mode)
            })
            .ok_or_else(|| {
                owner_error(
                    "workbench_route_unavailable",
                    "The selected client or edit mode is unavailable. Use workbench clients.",
                )
            })?;
        Ok(Self {
            owner,
            scope,
            conversation: id()?,
            draft: TurnDraft {
                revision: id()?,
                read_scope_id: observed.selection.scope_identity,
                destination: client.destination,
                prompt: String::new(),
                history: Vec::new(),
                skill: None,
                context_enabled: true,
                attachment_budget_bytes: None,
                evidence: Vec::new(),
            },
            edits: DraftEdits::default(),
            options,
            working_directory,
            review: None,
            confirmation: None,
            active: None,
        })
    }

    fn run(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let (permit, input) = console_lines()?;
        console_write(writeln!(
            cx.io.stderr,
            "Workbench chat\n{COMMANDS}\n{}",
            draft::COMMANDS
        ))?;
        self.prompt(cx, &permit)?;
        loop {
            self.renew()?;
            self.read_active(cx)
                .map_err(|error| unknown_if_active(error, self.active.is_some()))?;
            match input.recv_timeout(TICK) {
                Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Err(_)) => {
                    return Err(owner_error(
                        "workbench_terminal_input",
                        "Could not read a bounded UTF-8 console line.",
                    ));
                }
                Ok(Ok(Some(line))) => {
                    if line == "/exit" {
                        return Ok(());
                    }
                    if let Err(error) = self.line(cx, line, feedback::run) {
                        let lost = matches!(
                            error.code.as_str(),
                            "workbench_terminal_owner_lost"
                                | "workbench_send_outcome_unknown"
                                | "workbench_terminal_output"
                        );
                        if lost {
                            return Err(error);
                        }
                        fail(cx, &error);
                    }
                    self.prompt(cx, &permit)?;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn renew(&mut self) -> Result<(), ErrorLine> {
        self.owner
            .renew(&self.scope)
            .map_err(|error| unknown_if_active(error, self.active.is_some()))?;
        self.scope.renew()
    }

    fn prompt(&self, cx: &mut Context, permit: &SyncSender<()>) -> Result<(), ErrorLine> {
        if self.confirmation.is_none() {
            console_write(write!(cx.io.stderr, "workbench> "))?;
        }
        console_write(cx.io.stderr.flush())?;
        permit
            .send(())
            .map_err(|_| owner_error("workbench_terminal_input", "Console input closed."))
    }

    fn line(
        &mut self,
        cx: &mut Context,
        line: String,
        feedback_form: impl FnOnce(&mut Context) -> u8,
    ) -> Result<(), ErrorLine> {
        if let Some(confirmed) = consume_confirmation(&mut self.confirmation, &line) {
            if confirmed {
                return self.send(cx);
            }
            return console_write(writeln!(cx.io.stderr, "Send cancelled."));
        }
        let (verb, arg) = line.split_once(' ').unwrap_or((&line, ""));
        match verb {
            "/preview" if arg.is_empty() => self.prepare(cx),
            "/send" if self.review.is_some() && self.active.is_none() => {
                let challenge = id()?;
                console_write(writeln!(
                    cx.io.stderr,
                    "Type SEND {} to confirm this preview, or press Enter to cancel.",
                    challenge_text(&challenge)
                ))?;
                self.confirmation = Some(challenge);
                Ok(())
            }
            "/send" => Err(owner_error(
                "workbench_preview_required",
                "Review a native preview before Send. Finish or stop any active turn.",
            )),
            "/stop" => self.stop(cx),
            "/permission" => self.permission(cx, arg),
            "/feedback" if arg.is_empty() => with_feedback_renewal(
                || self.renew(),
                || {
                    feedback_form(cx);
                },
            ),
            "/search" if !arg.is_empty() => self.read_tool(cx, "airk_search", "query", arg),
            "/help" if !arg.is_empty() => self.read_tool(cx, "airk_help", "topic", arg),
            "/help" => console_write(writeln!(cx.io.stderr, "{COMMANDS}\n{}", draft::COMMANDS)),
            _ => {
                let text = if verb.starts_with('/') { arg } else { &line };
                match self.edits.apply(&mut self.draft, verb, text)? {
                    Action::Changed => self.edit(cx),
                    Action::Display(value) if draft::display(cx, &value) == 0 => Ok(()),
                    Action::Display(_) => Err(owner_error(
                        "workbench_terminal_output",
                        "Could not write the Workbench draft observation.",
                    )),
                    Action::Unhandled => Err(owner_error("usage", "Unknown command. Use /help.")),
                }
            }
        }
    }

    fn edit(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        self.review = None;
        if self.active.is_some() {
            return console_write(writeln!(
                cx.io.stderr,
                "Draft edited. Preview after the current turn settles."
            ));
        }
        self.prepare(cx)
    }

    fn prepare(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        self.review = None;
        if self.active.is_some() {
            return Err(owner_error(
                "workbench_active_turn_conflict",
                "Wait for the current turn to settle or use /stop.",
            ));
        }
        let captured_scope = self.scope.observe()?;
        self.draft.read_scope_id = captured_scope.selection.scope_identity;
        let edit_mode = self.options.edit_mode.into();
        let turn_kind = if edit_mode == EditMode::ReadOnly {
            TurnKind::ReadOnly
        } else {
            TurnKind::Work
        };
        let request = Request::PrepareTurn(Box::new(WorkbenchPrepareTurn {
            conversation_id: self.conversation,
            draft: self.draft.clone(),
            viewed_revision: self.draft.revision,
            captured_scope: captured_scope.clone(),
            adapter_id: self.options.adapter.clone(),
            working_directory: self.working_directory.clone(),
            history: History::Fresh,
            turn_kind,
            edit_mode,
        }));
        let Outcome::TurnPrepared {
            result,
            binding,
            billing,
        } = self.owner.exchange(&self.scope, request)?
        else {
            return Err(owner_lost());
        };
        render_preview(cx, &result, &binding, billing, &captured_scope)?;
        match result.outcome {
            TurnOutcome::Ready { request, .. }
                if request.prompt() == self.draft.prompt
                    && request.read_scope_id() == self.draft.read_scope_id
                    && request.destination() == binding.destination
                    && binding.adapter_id == self.options.adapter
                    && binding.effective_edit_mode == edit_mode
                    && binding.turn_kind == turn_kind =>
            {
                self.review = Some(Review {
                    packet: request,
                    scope: captured_scope,
                    binding: *binding,
                });
                Ok(())
            }
            TurnOutcome::Blocked { .. } => Ok(()),
            _ => Err(owner_error(
                "workbench_packet_binding_mismatch",
                "The native preview changed the reviewed turn binding.",
            )),
        }
    }

    fn send(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let review = self.review.take().ok_or_else(|| {
            owner_error(
                "workbench_preview_required",
                "Review a native preview before Send.",
            )
        })?;
        let current_scope = self.scope.observe()?;
        if current_scope != review.scope {
            return Err(owner_error(
                "stale_preview",
                "The Workbench scope changed. Preview the draft again.",
            ));
        }
        let click = id()?;
        let packet = review.packet.packet_id();
        let request = to_raw_value(&review.packet).map_err(|_| owner_lost())?;
        let claim =
            Request::WorkbenchAdmissionClaim(Box::new(WorkbenchAdmissionControl::Prepared {
                conversation_id: self.conversation,
                click_id: click,
                packet_id: packet,
                current_scope: Box::new(current_scope),
            }));
        if !matches!(
            self.owner.exchange(&self.scope, claim)?,
            Outcome::WorkbenchAdmissionHeld {}
        ) {
            return Err(owner_lost());
        }
        if let Some(code) = self.owner.take_recording_refusal() {
            console_write(writeln!(
                cx.io.stderr,
                "Recording unavailable ({})",
                serde_json::to_string(&code).expect("typed recording code")
            ))?;
        }
        let Outcome::Turn { turn } = self
            .owner
            .exchange(
                &self.scope,
                Request::Send(Box::new(WorkbenchSendTurn {
                    conversation_id: self.conversation,
                    click_id: click,
                    packet: request,
                    adapter_id: review.binding.adapter_id,
                    history: review.binding.history,
                    turn_kind: review.binding.turn_kind,
                    edit_mode: review.binding.effective_edit_mode,
                    allow_subagents: false,
                })),
            )
            .map_err(|error| unknown_if_active(error, true))?
        else {
            return Err(unknown_if_active(owner_lost(), true));
        };
        self.active = Some(Active {
            click,
            packet,
            cursor: None,
        });
        self.check_turn(&turn)?;
        render_turn(cx, &turn)
    }

    fn stop(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Err(owner_error(
                "workbench_turn_unavailable",
                "There is no active turn to stop.",
            ));
        };
        let Outcome::Turn { turn } = self.owner.exchange(
            &self.scope,
            Request::Stop {
                conversation_id: self.conversation,
                click_id: active.click,
                child_id: None,
            },
        )?
        else {
            return Err(owner_lost());
        };
        self.check_turn(&turn)?;
        render_turn(cx, &turn)
    }

    fn permission(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Err(owner_error(
                "workbench_permission_stale",
                "There is no active permission request.",
            ));
        };
        let (permission, choice) = arg
            .split_once(' ')
            .and_then(|(id, choice)| Some((id.parse().ok()?, choice)))
            .filter(|(_, choice)| !choice.is_empty())
            .ok_or_else(|| owner_error("usage", "Use /permission <id> <choice>."))?;
        let reply = self.owner.exchange(
            &self.scope,
            Request::DecidePermission {
                conversation_id: self.conversation,
                click_id: active.click,
                permission_id: permission,
                choice_id: choice.to_owned(),
            },
        )?;
        if !matches!(&reply, Outcome::PermissionRelayed { permission_id } if *permission_id == permission)
        {
            return Err(owner_lost());
        }
        if cx.output == Output::Json {
            return check_output(json_line(cx, &reply));
        }
        console_write(writeln!(cx.io.stderr, "Permission answer relayed."))
    }

    fn check_turn(&self, turn: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
        let active = self.active.as_ref().ok_or_else(owner_lost)?;
        if turn.receipt.owner_id != self.owner.owner_id
            || turn.receipt.conversation_id != self.conversation
            || turn.receipt.click_id != active.click
            || turn.receipt.packet_id != active.packet
        {
            return Err(owner_lost());
        }
        Ok(())
    }

    fn read_active(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Ok(());
        };
        let reply = self.owner.exchange(
            &self.scope,
            Request::Read {
                conversation_id: self.conversation,
                click_id: active.click,
                cursor: active.cursor.clone(),
            },
        )?;
        let Outcome::TurnRead {
            turn,
            events,
            next_cursor,
            gap,
        } = &reply
        else {
            return Err(owner_lost());
        };
        self.check_turn(turn)?;
        if *gap {
            console_write(writeln!(
                cx.io.stderr,
                "Some Workbench events are unavailable."
            ))?;
        }
        let settled = matches!(
            turn.phase,
            WorkbenchTurnPhase::Terminal | WorkbenchTurnPhase::Uncertain
        ) && !matches!(
            turn.stop_status,
            WorkbenchStopStatus::Running | WorkbenchStopStatus::Stopping
        );
        if cx.output == Output::Json && (!events.is_empty() || *gap || settled) {
            check_output(json_line(cx, &reply))?;
        }
        for event in events {
            render_event(cx, event)?;
        }
        if settled {
            if cx.output == Output::Text {
                render_turn(cx, turn)?;
            }
            self.active = None;
        } else if let (Some(active), Some(next_cursor)) = (&mut self.active, next_cursor) {
            active.cursor = Some(next_cursor.clone());
        }
        Ok(())
    }

    fn read_tool(
        &self,
        cx: &mut Context,
        tool: &str,
        key: &str,
        value: &str,
    ) -> Result<(), ErrorLine> {
        let response = self
            .scope
            .tool(tool, Map::from_iter([(key.into(), value.into())]))?;
        super::super::read_response(cx, response);
        Ok(())
    }
}

fn consume_confirmation(pending: &mut Option<Incarnation>, line: &str) -> Option<bool> {
    pending
        .take()
        .map(|challenge| line == format!("SEND {}", challenge_text(&challenge)))
}

fn challenge_text(challenge: &Incarnation) -> String {
    challenge.to_string()[..8].to_owned()
}

// Keep both leases alive while the feedback form owns the console. Chat
// output resumes from the turn's existing event cursor after the form closes.
fn with_feedback_renewal(
    mut renew: impl FnMut() -> Result<(), ErrorLine> + Send,
    form: impl FnOnce(),
) -> Result<(), ErrorLine> {
    thread::scope(|scope| {
        let (done, closed) = sync_channel::<()>(0);
        let renewals = thread::Builder::new()
            .name("workbench-feedback-renewal".into())
            .spawn_scoped(scope, move || {
                while closed.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                    renew()?;
                }
                Ok(())
            })
            .map_err(|_| owner_error("workbench_terminal_input", "Could not open feedback."))?;
        form();
        drop(done);
        renewals
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

type ConsoleLines = Receiver<io::Result<Option<String>>>;

fn console_lines() -> Result<(SyncSender<()>, ConsoleLines), ErrorLine> {
    let (permit, requests) = sync_channel(1);
    let (lines, input) = sync_channel(1);
    thread::Builder::new()
        .name("workbench-terminal-input".into())
        .spawn(move || {
            let stdin = io::stdin();
            for () in requests {
                // A modal feedback form can borrow stdin between chat reads.
                let result = read_line(&mut stdin.lock());
                let finished = !matches!(result, Ok(Some(_)));
                if lines.send(result).is_err() || finished {
                    break;
                }
            }
        })
        .map_err(|_| owner_error("workbench_terminal_input", "Could not start console input."))?;
    Ok((permit, input))
}

fn render_preview(
    cx: &mut Context,
    result: &TurnResult,
    binding: &WorkbenchAdmissionBinding,
    billing: WorkbenchBilling,
    scope: &SelectedScopeObservation,
) -> Result<(), ErrorLine> {
    if cx.output == Output::Json {
        check_output(json_line(
            cx,
            &serde_json::json!({"status":"turn_prepared","result":result,"binding":binding,"billing":billing}),
        ))?;
    }
    let (request, receipt) = match &result.outcome {
        TurnOutcome::Ready { request, receipt } => (request, receipt),
        TurnOutcome::Blocked { reason, .. } => {
            return console_write(writeln!(
                cx.io.stderr,
                "Native preview blocked ({reason:?}). Edit the draft."
            ));
        }
    };
    let billing = match billing {
        WorkbenchBilling::Unknown => "unknown",
    };
    let output = &mut cx.io.stderr;
    console_write(writeln!(
        output,
        "\nDestination: {}\nWorking folder: {}\nExecutable: {}\nAdapter: {} ({})\nEdit mode: {:?}\nBilling: {billing}",
        safe(&binding.destination, false),
        safe(&binding.working_directory, false),
        safe(&binding.executable, false),
        safe(&binding.adapter_id, false),
        safe(&binding.adapter_version, false),
        binding.effective_edit_mode,
    ))?;
    if let Some(folder) = &binding.intended_write_folder {
        console_write(writeln!(
            output,
            "Intended write folder: {}",
            safe(folder, false)
        ))?;
    }
    for project in &scope.project_ids {
        console_write(writeln!(output, "Read Project: {project}"))?;
    }
    for index in &scope.index_ids {
        console_write(writeln!(output, "Read index: {index}"))?;
    }
    console_write(writeln!(
        output,
        "Packet: {}\nPrompt ({} UTF-8 bytes):\n{}",
        request.packet_id(),
        request.prompt().len(),
        safe(request.prompt(), true)
    ))?;
    let attachment = std::str::from_utf8(request.attachment_bytes()).map_err(|_| owner_lost())?;
    console_write(writeln!(
        output,
        "Attachment ({} of {} UTF-8 bytes, SHA-256 {}):\n{}\nUse /send to confirm this preview.",
        receipt.attachment_bytes,
        receipt.attachment_budget_bytes,
        request.packet_sha256(),
        safe(attachment, true)
    ))?;
    console_write(output.flush())
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.owner.close(&self.scope);
    }
}

fn render_turn(cx: &mut Context, turn: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
    if cx.output == Output::Json {
        return check_output(json_line(
            cx,
            &serde_json::json!({"status":"turn","turn":turn}),
        ));
    }
    let phase = match turn.phase {
        WorkbenchTurnPhase::Admitted => "Turn admitted",
        WorkbenchTurnPhase::Acknowledged => "Turn acknowledged",
        WorkbenchTurnPhase::Streaming => "Turn streaming",
        WorkbenchTurnPhase::WaitingForApproval => "Turn awaiting permission",
        WorkbenchTurnPhase::Terminal => "Turn settled",
        WorkbenchTurnPhase::Uncertain => "Turn outcome unknown",
    };
    console_write(writeln!(cx.io.stderr, "{phase}."))
}

fn render_event(cx: &mut Context, event: &WorkbenchOwnerEvent) -> Result<(), ErrorLine> {
    match event {
        WorkbenchOwnerEvent::Output { text, .. } if cx.output == Output::Text => {
            console_write(write!(cx.io.stdout, "{}", safe(text, true)))?;
            console_write(cx.io.stdout.flush())
        }
        WorkbenchOwnerEvent::Child { child, .. } => {
            use crate::contract::workbench_agent::ChildDisplayState;
            let state = match ChildDisplayState::for_child(child) {
                ChildDisplayState::Working => "Working",
                ChildDisplayState::NeedsYou => "Needs you",
                ChildDisplayState::Done => "Done",
                ChildDisplayState::Blocked => "Blocked",
                ChildDisplayState::Idle => "Idle",
            };
            console_write(writeln!(cx.io.stderr, "Child {} · {state}", child.child_id))
        }
        WorkbenchOwnerEvent::PermissionRequest {
            permission_id,
            child_id,
            action,
            target_path,
            target_root,
            outside_write_root,
            options,
            ..
        } => {
            if let Some(child_id) = child_id {
                console_write(writeln!(cx.io.stderr, "Child {child_id} needs a decision."))?;
            }
            console_write(writeln!(
                cx.io.stderr,
                "Permission {permission_id}: {}",
                safe(action, false)
            ))?;
            if let Some(path) = target_path {
                console_write(writeln!(cx.io.stderr, "Path: {}", safe(path, false)))?;
            }
            if let Some(root) = target_root {
                console_write(writeln!(cx.io.stderr, "Write root: {}", safe(root, false)))?;
            }
            let scope = match outside_write_root {
                Some(false) => "inside write root",
                Some(true) => "outside write root",
                None => "scope unknown",
            };
            console_write(writeln!(cx.io.stderr, "Target scope: {scope}"))?;
            for opt in options {
                console_write(writeln!(
                    cx.io.stderr,
                    "/permission {permission_id} {}  {}",
                    safe(&opt.choice_id, false),
                    safe(&opt.label, false)
                ))?;
            }
            console_write(cx.io.stderr.flush())
        }
        _ => Ok(()),
    }
}

fn safe(text: &str, multiline: bool) -> std::borrow::Cow<'_, str> {
    super::super::record_text::safe(text, multiline)
}

fn check_output(code: u8) -> Result<(), ErrorLine> {
    if code == 0 {
        Ok(())
    } else {
        Err(output_error())
    }
}

fn console_write(result: io::Result<()>) -> Result<(), ErrorLine> {
    result.map_err(|_| output_error())
}

fn output_error() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Internal,
        "workbench_terminal_output",
        false,
        "Could not display terminal output.",
    )
}

fn owner_error(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

fn unknown_if_active(error: ErrorLine, active: bool) -> ErrorLine {
    if active && error.code == "workbench_terminal_owner_lost" {
        owner_error(
            "workbench_send_outcome_unknown",
            "The owner channel closed after Send may have started. The turn was not retried.",
        )
    } else {
        error
    }
}

#[cfg(test)]
mod tests;
