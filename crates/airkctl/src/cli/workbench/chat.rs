// SPDX-License-Identifier: Apache-2.0
//! Inert one-shot previews and entry to the foreground Workbench console.
use super::{Context, Selection, fail, unavailable, usage};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::{ConsoleOptions, PreviewBinding},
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

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod draft;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod live;

const INPUT_LIMIT: usize = MAX_TURN_REQUEST_JSON_BYTES;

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
pub(super) fn read_line(input: &mut dyn Read) -> io::Result<Option<String>> {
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

pub(super) fn console(cx: &mut Context, selection: Selection, launch: ConsoleOptions) -> u8 {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return usage(
            cx,
            "Workbench needs interactive input and diagnostics. Use workbench search, preview or record for one-shot work.",
        );
    }
    if cx.output == super::super::Output::Json && io::stdout().is_terminal() {
        return usage(
            cx,
            "Redirect --output json stdout to a separate sink for the interactive Workbench.",
        );
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    return live::run(cx, selection, launch);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (selection, launch);
        owner_unavailable(cx)
    }
}
