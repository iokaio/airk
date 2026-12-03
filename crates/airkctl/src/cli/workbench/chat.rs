// SPDX-License-Identifier: Apache-2.0
//! Terminal composer with local previews and a Windows live owner.
use super::super::feedback;
use super::{Context, Selection, dispatch, fail, unavailable, usage};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::{ChatOptions, Command as WorkbenchCommand, PreviewBinding, ReadInput},
};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    workbench_packet::{MAX_TURN_REQUEST_JSON_BYTES, TurnDraft, TurnOutcome, freeze_turn},
};
use std::{
    fs::File,
    io::{self, IsTerminal, Read},
    path::PathBuf,
};

mod draft;
#[cfg(windows)]
mod live;

const INPUT_LIMIT: usize = MAX_TURN_REQUEST_JSON_BYTES;
const COMMANDS: &str = "/search <query>  /help [topic]  /preview  /send  /feedback  /exit";

pub(super) fn owner_unavailable(cx: &mut Context) -> u8 {
    unavailable(
        cx,
        "workbench_terminal_owner_unavailable",
        "The host has not admitted a live terminal owner. A local preview grants no Send authority.",
    )
}

fn id() -> Result<Incarnation, ErrorLine> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| {
        ErrorLine::new(
            ExitClass::Internal,
            "internal",
            false,
            "Could not create a draft identity.",
        )
    })?;
    Ok(Incarnation::from_bytes(bytes))
}

fn new_draft(binding: PreviewBinding) -> Result<Option<TurnDraft>, ErrorLine> {
    let (Some(scope_id), Some(destination)) = (binding.scope_id, binding.destination) else {
        return Ok(None);
    };
    let read_scope_id = scope_id
        .parse::<Sha256Digest>()
        .map_err(|_| ErrorLine::new(ExitClass::Usage, "usage", false, "Invalid --scope-id."))?;
    Ok(Some(TurnDraft {
        revision: id()?,
        read_scope_id,
        destination,
        prompt: String::new(),
        history: Vec::new(),
        skill: None,
        context_enabled: true,
        attachment_budget_bytes: None,
        evidence: Vec::new(),
    }))
}

fn show_preview(cx: &mut Context, draft: &TurnDraft) -> u8 {
    let packet_id = match id() {
        Ok(id) => id,
        Err(error) => return fail(cx, &error),
    };
    let result = freeze_turn(draft, draft.revision, packet_id);
    let output = match cx.output {
        super::Output::Json => super::super::json_line(cx, &result),
        super::Output::Text => match serde_json::to_value(&result) {
            Ok(value) => super::print_json(cx, &value),
            Err(_) => {
                return super::operation_failed(
                    cx,
                    "Could not serialize the Workbench preview.".into(),
                );
            }
        },
    };
    if let TurnOutcome::Blocked { reason, .. } = result.outcome {
        let code = match reason {
            airk_core::workbench_packet::BlockReason::StalePreview => "stale_preview",
            airk_core::workbench_packet::BlockReason::InvalidDraft => "invalid_draft",
            airk_core::workbench_packet::BlockReason::OversizedPins => "oversized_pins",
            airk_core::workbench_packet::BlockReason::RequestTooLarge => "request_too_large",
        };
        return fail(
            cx,
            &ErrorLine::new(
                ExitClass::Refused,
                code,
                false,
                "Workbench preview was refused.",
            ),
        );
    }
    output
}

fn read_prompt(input: &mut dyn Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    input
        .take((INPUT_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > INPUT_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "prompt exceeds the input limit",
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn preview(
    cx: &mut Context,
    binding: PreviewBinding,
    prompt_file: Option<PathBuf>,
    full_draft: bool,
) -> u8 {
    if full_draft {
        let draft =
            super::super::bounded(cx.io.stdin, crate::contract::MAX_REQUEST_FRAME_BYTES as u64)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<TurnDraft>(&bytes).ok());
        return match draft {
            Some(draft) => show_preview(cx, &draft),
            None => fail(
                cx,
                &ErrorLine::new(
                    ExitClass::Usage,
                    "invalid_draft",
                    false,
                    "Expected a bounded native TurnDraft JSON on stdin.",
                ),
            ),
        };
    }
    let mut draft = match new_draft(binding) {
        Ok(Some(draft)) => draft,
        Ok(None) => return usage(cx, "preview requires --scope-id and --destination"),
        Err(error) => return fail(cx, &error),
    };
    let prompt = match prompt_file {
        Some(path) => File::open(path).and_then(|mut file| {
            if !file.metadata()?.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a regular file",
                ));
            }
            read_prompt(&mut file)
        }),
        None => read_prompt(cx.io.stdin),
    };
    match prompt {
        Ok(prompt) => {
            draft.prompt = prompt;
            show_preview(cx, &draft)
        }
        Err(_) => usage(cx, "could not read a bounded UTF-8 prompt"),
    }
}

// Read one bounded line without consuming bytes needed by a later action.
// StdinLock supplies buffering when this command is run by the executable.
fn read_line(input: &mut dyn Read) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let mut byte = [0_u8];
    loop {
        match input.read(&mut byte)? {
            0 if bytes.is_empty() => return Ok(None),
            0 => break,
            _ if byte[0] == b'\n' => break,
            _ if bytes.len() < INPUT_LIMIT => bytes.push(byte[0]),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "line exceeds the input limit",
                ));
            }
        }
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn run(
    cx: &mut Context,
    selection: Selection,
    _plain: bool,
    binding: PreviewBinding,
    live: ChatOptions,
) -> u8 {
    if !io::stdin().is_terminal() {
        return usage(
            cx,
            "chat requires a terminal; pipe UTF-8 to workbench preview for a local preview",
        );
    }
    if live.project.is_some() {
        #[cfg(windows)]
        return live::run(cx, selection, live);
        #[cfg(not(windows))]
        return owner_unavailable(cx);
    }
    let mut draft = match new_draft(binding) {
        Ok(draft) => draft,
        Err(error) => return fail(cx, &error),
    };
    let mut edits = draft::DraftEdits::default();
    if writeln!(
        cx.io.stderr,
        "Workbench terminal composer. Use --project and --index to admit a live turn.\n{COMMANDS}\n{}",
        draft::COMMANDS
    )
    .is_err()
    {
        return ExitClass::Internal.code();
    }
    loop {
        if write!(cx.io.stderr, "workbench> ")
            .and_then(|()| cx.io.stderr.flush())
            .is_err()
        {
            return ExitClass::Internal.code();
        }
        let line = match read_line(cx.io.stdin) {
            Ok(Some(line)) => line,
            Ok(None) => return ExitClass::Success.code(),
            Err(_) => return usage(cx, "could not read a bounded UTF-8 line"),
        };
        let (verb, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let read = match verb {
            "/exit" => return ExitClass::Success.code(),
            "/send" | "/stop" | "/permission" | "/subagents" => {
                owner_unavailable(cx);
                continue;
            }
            "/feedback" if arg.is_empty() => {
                feedback::run(cx);
                continue;
            }
            "/help" if arg.is_empty() => {
                if writeln!(cx.io.stderr, "{COMMANDS}\n{}", draft::COMMANDS).is_err() {
                    return ExitClass::Internal.code();
                }
                continue;
            }
            "/search" if !arg.is_empty() => Some(WorkbenchCommand::Search {
                query: Some(arg.into()),
                input: ReadInput::default(),
            }),
            "/help" => Some(WorkbenchCommand::Help {
                topic: Some(arg.into()),
                input: ReadInput::default(),
            }),
            _ => None,
        };
        if let Some(action) = read {
            dispatch(
                cx,
                super::Command::Workbench {
                    action,
                    json: false,
                },
                selection.clone(),
            );
            continue;
        }
        let Some(draft) = draft.as_mut() else {
            usage(cx, "local preview requires --scope-id and --destination");
            continue;
        };
        if verb == "/preview" && arg.is_empty() {
            show_preview(cx, draft);
            continue;
        }
        let text = if verb.starts_with('/') { arg } else { &line };
        match edits.apply(draft, verb, text) {
            Ok(draft::Action::Changed) => {
                show_preview(cx, draft);
            }
            Ok(draft::Action::Display(value)) => {
                draft::display(cx, &value);
            }
            Ok(draft::Action::Unhandled) => {
                usage(cx, "Unknown command. Use /help.");
            }
            Err(error) => {
                fail(cx, &error);
            }
        }
    }
}
