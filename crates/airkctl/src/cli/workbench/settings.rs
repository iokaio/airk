// SPDX-License-Identifier: Apache-2.0
//! Workbench projections over the revision-checked owner settings routes.

use super::super::{
    Context, Located, Output, Selection, agent_settings, control, fail, json_line, print_json,
    record_disclosure, usage, verified_service,
};
use crate::{
    contract::ExitClass,
    workbench::{RecordSettingsCommand, SettingState, SettingsCommand},
};
use airk_core::{
    agent_assist::settings::{SettingChange, SettingsApply},
    service::ControlMethod,
};
use serde_json::Value;

const CHILD_CAUTION: &str = "More than four child starts per turn may increase model use and cost. Confirm the exact limit with --accept-caution-for.";
const DISCLOSURE_CAUTION: &str =
    "Local programs running as you can read saved records when full text is enabled.";

pub(in crate::cli) fn run(cx: &mut Context, selection: Selection, action: SettingsCommand) -> u8 {
    match action {
        SettingsCommand::Show => show(cx, &selection),
        SettingsCommand::Project {
            view,
            validate_file,
        } => super::super::settings_command(cx, selection, view, validate_file),
        SettingsCommand::Apply => {
            // The request can name a recording key, so it takes the full check.
            let control = match Located::verified(&selection).and_then(Located::observe) {
                Ok(control) => control,
                Err(line) => return fail(cx, &line),
            };
            let request =
                super::super::bounded(cx.io.stdin, airk_core::service::MAX_FRAME_BYTES as u64)
                    .and_then(|bytes| {
                        serde_json::from_slice(&bytes)
                            .map_err(|error| crate::registration::failed(&error.to_string()))
                    });
            match request.and_then(|request| {
                agent_settings(&control, ControlMethod::AgentSettingsApplyOwner { request })
            }) {
                Ok(document) => json_line(cx, &document),
                Err(error) => fail(cx, &error),
            }
        }
        SettingsCommand::Permission {
            agent,
            action,
            expected_revision,
            accept_risk,
        } => {
            use airk_core::agent_assist::settings::workbench_permissions::{
                FULL_ACCESS_WARNING, PermissionChange, PermissionQuery, PermissionUpdate,
            };
            let args = (action.change(), expected_revision);
            let change = match args {
                (None, None) if !accept_risk => None,
                (Some(change), Some(expected_revision)) if !expected_revision.is_empty() => {
                    if (change == PermissionChange::AcknowledgeFullAccess) != accept_risk {
                        return usage(
                            cx,
                            "Acknowledgement requires --accept-risk. Full access lets the agent edit files and run commands without asking.",
                        );
                    }
                    Some(PermissionUpdate {
                        action_token: None,
                        agent,
                        expected_revision,
                        change,
                    })
                }
                _ => {
                    return usage(
                        cx,
                        "Use show to read the current revision. Each change requires --expected-revision.",
                    );
                }
            };
            let control = match control(cx, &selection) {
                Ok(control) => control,
                Err(code) => return code,
            };
            let result = match change {
                Some(update) => {
                    if accept_risk && warn(cx, FULL_ACCESS_WARNING).is_err() {
                        return ExitClass::Internal.code();
                    }
                    crate::workbench::permissions::update(&control, None, update)
                }
                None => crate::workbench::permissions::review(
                    &control,
                    None,
                    PermissionQuery { agent, draft: None },
                ),
            };
            match result {
                Ok(review) => render(cx, &serde_json::json!(review)),
                Err(code) => fail(
                    cx,
                    &crate::contract::ErrorLine::new(ExitClass::Refused, code, false, code),
                ),
            }
        }
        SettingsCommand::ChildLimit {
            limit,
            expected_revision,
            accept_caution_for,
        } => {
            if limit > 4 && warn(cx, CHILD_CAUTION).is_err() {
                return ExitClass::Internal.code();
            }
            apply(
                cx,
                &selection,
                expected_revision,
                vec![
                    change("workbench.childLimit", limit),
                    change(
                        "workbench.childLimitCautionAcceptedFor",
                        accept_caution_for.unwrap_or(0),
                    ),
                ],
            )
        }
        SettingsCommand::Tool {
            tool,
            state,
            expected_revision,
        } => apply(
            cx,
            &selection,
            expected_revision,
            vec![change(tool.key(), matches!(state, SettingState::On))],
        ),
    }
}

pub(super) fn records(cx: &mut Context, selection: Selection, action: RecordSettingsCommand) -> u8 {
    match action {
        RecordSettingsCommand::Set {
            class,
            expected_revision,
            capture,
            retention,
        } => {
            let mut changes = Vec::new();
            let name = class.key_segment();
            if let Some(capture) = capture {
                if !class.supports_capture() {
                    return usage(
                        cx,
                        "Capture applies to activity, conversation, saved query and reusable read plan records.",
                    );
                }
                changes.push(change(format!("workbench.records.{name}.capture"), capture));
            }
            if let Some(retention) = retention {
                changes.push(change(
                    format!("workbench.records.{name}.retention"),
                    retention,
                ));
            }
            apply(cx, &selection, expected_revision, changes)
        }
        RecordSettingsCommand::Disclosure { full_text } => {
            if full_text == Some(true) && warn(cx, DISCLOSURE_CAUTION).is_err() {
                return ExitClass::Internal.code();
            }
            let control = match verified_service(cx, &selection) {
                Ok(control) => control,
                Err(code) => return code,
            };
            match record_disclosure(&control, full_text) {
                Ok(document) => render(cx, &document),
                Err(error) => fail(cx, &error),
            }
        }
    }
}

fn warn(cx: &mut Context, caution: &str) -> std::io::Result<()> {
    writeln!(cx.io.stderr, "{caution}")?;
    cx.io.stderr.flush()
}

fn change(key: impl Into<String>, value: impl Into<Value>) -> SettingChange {
    SettingChange {
        key: key.into(),
        value: Some(value.into()),
    }
}

fn show(cx: &mut Context, selection: &Selection) -> u8 {
    settings(
        cx,
        selection,
        ControlMethod::AgentSettings {
            section: String::new(),
        },
    )
}

fn apply(
    cx: &mut Context,
    selection: &Selection,
    expected_revision: String,
    changes: Vec<SettingChange>,
) -> u8 {
    let request = SettingsApply {
        expected_revision,
        section: String::new(),
        changes,
        restore_all: false,
        remove_section: false,
    };
    settings(
        cx,
        selection,
        ControlMethod::AgentSettingsApplyOwner { request },
    )
}

/// Capture and retention are recording controls and take the full check. The
/// other keys `apply` writes are ordinary settings of the running service.
fn settings(cx: &mut Context, selection: &Selection, method: ControlMethod) -> u8 {
    let recording = matches!(&method, ControlMethod::AgentSettingsApplyOwner { request }
        if request.changes.iter().any(|change| change.key.starts_with("workbench.records.")));
    let control = if recording {
        verified_service(cx, selection)
    } else {
        control(cx, selection)
    };
    let control = match control {
        Ok(control) => control,
        Err(code) => return code,
    };
    match agent_settings(&control, method) {
        Ok(document) => render(cx, &document),
        Err(error) => fail(cx, &error),
    }
}

fn render(cx: &mut Context, document: &Value) -> u8 {
    match cx.output {
        Output::Json => json_line(cx, document),
        Output::Text => print_json(cx, document),
    }
}
